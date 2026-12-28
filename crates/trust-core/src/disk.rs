//! Where the space went: folder tree, largest files, file types.

use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BinaryHeap, HashMap};
use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::safety::is_link_or_cloud;
use crate::util::{Progress, to_ms};
use crate::{Ctx, Error, Result};

const LARGEST: usize = 300;

pub struct Dir {
    name: Box<str>,
    size: u64,
    files: u64,
    dirs: Vec<Dir>,
}

/// Result of one analysis, kept in memory so the UI can walk through it.
pub struct Tree {
    root: PathBuf,
    top: Dir,
    pub largest: Vec<LargeFile>,
    pub types: Vec<FileType>,
    /// Folders that could not be read.
    pub denied: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct LargeFile {
    pub size: u64,
    pub modified: u64,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileType {
    pub ext: String,
    pub size: u64,
    pub files: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Child {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub files: u64,
    pub dir: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub path: PathBuf,
    pub size: u64,
    pub files: u64,
    pub children: Vec<Child>,
}

struct Walker<'a> {
    ctx: &'a Ctx,
    largest: Mutex<BinaryHeap<Reverse<LargeFile>>>,
    /// Size of the smallest file in `largest` once it is full.
    floor: AtomicU64,
    types: Mutex<HashMap<String, (u64, u64)>>,
    files: AtomicU64,
    bytes: AtomicU64,
    denied: AtomicU64,
}

impl Walker<'_> {
    fn walk(&self, path: &Path, name: Box<str>) -> Dir {
        let mut dir = Dir { name, size: 0, files: 0, dirs: vec![] };
        if self.ctx.cancelled() {
            return dir;
        }
        let Ok(entries) = std::fs::read_dir(path) else {
            self.denied.fetch_add(1, Ordering::Relaxed);
            return dir;
        };
        let mut subs = vec![];
        let mut types: HashMap<String, (u64, u64)> = HashMap::new();
        for e in entries.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if is_link_or_cloud(&meta) {
                continue;
            }
            if meta.is_dir() {
                subs.push((e.path(), e.file_name().to_string_lossy().into_owned().into_boxed_str()));
                continue;
            }
            let size = meta.len();
            dir.size += size;
            dir.files += 1;
            let ext = e.path().extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            let t = types.entry(ext).or_default();
            t.0 += size;
            t.1 += 1;
            if size > self.floor.load(Ordering::Relaxed) {
                let mut l = self.largest.lock().unwrap();
                l.push(Reverse(LargeFile { size, modified: meta.modified().map(to_ms).unwrap_or(0), path: e.path() }));
                if l.len() > LARGEST {
                    l.pop();
                    self.floor.store(l.peek().map_or(0, |f| f.0.size), Ordering::Relaxed);
                }
            }
        }
        if !types.is_empty() {
            let mut all = self.types.lock().unwrap();
            for (k, (s, n)) in types {
                let t = all.entry(k).or_default();
                t.0 += s;
                t.1 += n;
            }
        }
        let files = self.files.fetch_add(dir.files, Ordering::Relaxed) + dir.files;
        let bytes = self.bytes.fetch_add(dir.size, Ordering::Relaxed) + dir.size;
        if files / 5000 != (files - dir.files) / 5000 {
            self.ctx.report(Progress {
                percent: None,
                message: path.display().to_string(),
                items: files,
                bytes,
                ..Default::default()
            });
        }
        dir.dirs = subs.into_par_iter().map(|(p, n)| self.walk(&p, n)).collect();
        for d in &dir.dirs {
            dir.size += d.size;
            dir.files += d.files;
        }
        dir.dirs.sort_by_key(|d| Reverse(d.size));
        dir
    }
}

pub fn analyze(root: &Path, ctx: &Ctx) -> Result<Tree> {
    if !root.is_absolute() || !root.is_dir() {
        return Err(Error::NotFound(root.display().to_string()));
    }
    let w = Walker {
        ctx,
        largest: Default::default(),
        floor: AtomicU64::new(0),
        types: Default::default(),
        files: Default::default(),
        bytes: Default::default(),
        denied: Default::default(),
    };
    let top = w.walk(root, root.display().to_string().into());
    ctx.check()?;
    let mut largest: Vec<LargeFile> = w.largest.into_inner().unwrap().into_iter().map(|r| r.0).collect();
    largest.sort_by(|a, b| b.cmp(a));
    let mut types: Vec<FileType> =
        w.types.into_inner().unwrap().into_iter().map(|(ext, (size, files))| FileType { ext, size, files }).collect();
    types.sort_by_key(|t| Reverse(t.size));
    types.truncate(40);
    Ok(Tree { root: root.into(), top, largest, types, denied: w.denied.into_inner() })
}

impl Tree {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// One folder of the analysis: its subfolders by size, plus its own files as they are now.
    pub fn view(&self, path: &Path) -> Result<View> {
        let missing = || Error::NotFound(path.display().to_string());
        let mut dir = &self.top;
        for c in path.strip_prefix(&self.root).map_err(|_| missing())?.components() {
            let name = c.as_os_str().to_string_lossy();
            dir = dir.dirs.iter().find(|d| *d.name == *name).ok_or_else(missing)?;
        }
        let mut children: Vec<Child> = dir
            .dirs
            .iter()
            .map(|d| Child { name: d.name.to_string(), path: path.join(&*d.name), size: d.size, files: d.files, dir: true })
            .collect();
        for e in std::fs::read_dir(path).into_iter().flatten().flatten() {
            if let Ok(m) = e.metadata()
                && m.is_file()
                && !is_link_or_cloud(&m)
            {
                let name = e.file_name().to_string_lossy().into_owned();
                children.push(Child { name, path: e.path(), size: m.len(), files: 1, dir: false });
            }
        }
        children.sort_by_key(|c| Reverse(c.size));
        children.truncate(500);
        Ok(View { path: path.into(), size: dir.size, files: dir.files, children })
    }

    pub fn contains_file(&self, path: &Path) -> bool {
        self.largest.iter().any(|f| f.path == path)
    }

    pub fn forget(&mut self, paths: &[PathBuf]) {
        self.largest.retain(|f| !paths.contains(&f.path));
    }
}

pub fn folder_size(path: &Path, ctx: &Ctx) -> Result<u64> {
    ctx.check()?;
    let mut subs = vec![];
    let mut size = 0;
    for e in std::fs::read_dir(path).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        if is_link_or_cloud(&m) {
            continue;
        }
        if m.is_dir() { subs.push(e.path()) } else { size += m.len() }
    }
    let below = subs.par_iter().map(|p| folder_size(p, ctx)).collect::<Result<Vec<_>>>()?;
    Ok(size + below.into_iter().sum::<u64>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_add_up() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        std::fs::create_dir_all(p.join("a/b")).unwrap();
        std::fs::write(p.join("a/b/x.bin"), [0; 300]).unwrap();
        std::fs::write(p.join("a/y.txt"), [0; 20]).unwrap();
        std::fs::write(p.join("z.txt"), [0; 5]).unwrap();
        let tree = analyze(p, &Ctx::quiet()).unwrap();
        let v = tree.view(p).unwrap();
        assert_eq!((v.size, v.files), (325, 3));
        assert_eq!((v.children[0].name.as_str(), v.children[0].size, v.children[0].dir), ("a", 320, true));
        assert_eq!(tree.view(&p.join("a")).unwrap().children.len(), 2);
        assert_eq!(tree.largest[0].size, 300);
        assert_eq!(tree.types.iter().find(|t| t.ext == "txt").unwrap().size, 25);
        assert!(tree.view(Path::new(r"C:\Windows")).is_err());
        assert_eq!(folder_size(p, &Ctx::quiet()).unwrap(), 325);
    }
}
