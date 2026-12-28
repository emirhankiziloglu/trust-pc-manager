//! Files with identical content. Stages as in czkawka: same size, same first 16 KB, same full hash.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::safety::{Guard, Policy, is_link_or_cloud};
use crate::util::{Progress, to_ms};
use crate::{Ctx, Error, Result};

const HEAD: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DupFile {
    pub path: PathBuf,
    pub modified: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    /// Size of one copy.
    pub size: u64,
    pub files: Vec<DupFile>,
}

struct Found {
    path: PathBuf,
    size: u64,
    modified: u64,
}

fn collect(dir: &Path, min: u64, guard: &Guard, ctx: &Ctx, count: &AtomicU64) -> Vec<Found> {
    if ctx.cancelled() {
        return vec![];
    }
    let mut out = vec![];
    let mut subs = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        let path = e.path();
        if is_link_or_cloud(&m) || guard.check_literal(&path, Policy::UserPicked).is_err() {
            // Folders that only contain something protected still have to be searched.
            if !m.is_dir() || is_link_or_cloud(&m) || guard.check_literal(&path.join("x"), Policy::UserPicked).is_err() {
                continue;
            }
        }
        if m.is_dir() {
            subs.push(path);
        } else if m.len() >= min.max(1) {
            out.push(Found { path, size: m.len(), modified: m.modified().map(to_ms).unwrap_or(0) });
        }
    }
    let n = count.fetch_add(out.len() as u64, Ordering::Relaxed);
    ctx.report(Progress {
        percent: None,
        message: dir.display().to_string(),
        items: n,
        bytes: 0,
        ..Default::default()
    });
    out.extend(
        subs.into_par_iter()
            .flat_map_iter(|d| collect(&d, min, guard, ctx, count))
            .collect::<Vec<_>>(),
    );
    out
}

fn head_hash(p: &Path) -> Option<blake3::Hash> {
    let mut buf = Vec::with_capacity(HEAD);
    File::open(p).ok()?.take(HEAD as u64).read_to_end(&mut buf).ok()?;
    Some(blake3::hash(&buf))
}

fn full_hash(p: &Path, ctx: &Ctx, done: &AtomicU64, total: u64) -> Option<blake3::Hash> {
    let mut f = File::open(p).ok()?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if ctx.cancelled() {
            return None;
        }
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            return Some(h.finalize());
        }
        h.update(&buf[..n]);
        let d = done.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
        ctx.report(Progress {
            percent: Some((d as f64 / total.max(1) as f64 * 100.0).min(100.0) as f32),
            message: p.display().to_string(),
            items: 0,
            bytes: d,
            ..Default::default()
        });
    }
}

/// Volume and file number. Two paths with the same id are one file with two names (hard link).
fn file_id(p: &Path) -> Option<(u32, u64)> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
    let f = File::open(p).ok()?;
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i).ok()? };
    Some((i.dwVolumeSerialNumber, (u64::from(i.nFileIndexHigh) << 32) | u64::from(i.nFileIndexLow)))
}

fn split<K: std::hash::Hash + Eq + Send>(files: Vec<Found>, key: impl Fn(&Found) -> Option<K> + Sync) -> Vec<Vec<Found>> {
    let keyed: Vec<(Option<K>, Found)> = files.into_par_iter().map(|f| (key(&f), f)).collect();
    let mut map: HashMap<K, Vec<Found>> = HashMap::new();
    for (k, f) in keyed {
        if let Some(k) = k {
            map.entry(k).or_default().push(f);
        }
    }
    map.into_values().filter(|g| g.len() > 1).collect()
}

pub fn find(roots: &[PathBuf], min_size: u64, guard: &Guard, ctx: &Ctx) -> Result<Vec<Group>> {
    let count = AtomicU64::new(0);
    let mut seen = HashSet::new();
    let mut files: Vec<Found> = vec![];
    for r in roots.iter().filter(|r| r.is_absolute()) {
        // One root may contain another.
        files.extend(collect(r, min_size, guard, ctx, &count).into_iter().filter(|f| seen.insert(f.path.clone())));
    }
    ctx.check()?;
    let same_size = split(files, |f| Some(f.size));
    let same_head: Vec<Vec<Found>> = same_size
        .into_par_iter()
        .flat_map_iter(|g| {
            let mut ids = HashSet::new();
            let g = g.into_iter().filter(|f| file_id(&f.path).is_some_and(|i| ids.insert(i))).collect::<Vec<_>>();
            if ctx.cancelled() { vec![] } else { split(g, |f| head_hash(&f.path)) }
        })
        .collect();
    ctx.check()?;
    let total = same_head.iter().flatten().filter(|f| f.size > HEAD as u64).map(|f| f.size).sum();
    let done = AtomicU64::new(0);
    let mut out: Vec<Group> = same_head
        .into_par_iter()
        .flat_map_iter(|g| {
            // Small files were already hashed completely.
            if g[0].size <= HEAD as u64 { vec![g] } else { split(g, |f| full_hash(&f.path, ctx, &done, total)) }
        })
        .map(|g| {
            let size = g[0].size;
            let mut files: Vec<DupFile> = g.into_iter().map(|f| DupFile { path: f.path, modified: f.modified }).collect();
            files.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.path.cmp(&b.path)));
            Group { id: files[0].path.display().to_string(), size, files }
        })
        .collect();
    ctx.check()?;
    out.sort_by_key(|g| std::cmp::Reverse(g.size * (g.files.len() as u64 - 1)));
    Ok(out)
}

/// Accepts a selection only if every group keeps a copy that still exists unchanged,
/// and every selected file is still the one that was compared.
pub fn validate(groups: &[Group], selected: &[PathBuf]) -> Result<()> {
    let same = |f: &DupFile, size: u64| {
        std::fs::symlink_metadata(&f.path)
            .is_ok_and(|m| m.len() == size && m.modified().map(to_ms).unwrap_or(0) == f.modified)
    };
    for p in selected {
        let g = groups
            .iter()
            .find(|g| g.files.iter().any(|f| f.path == *p))
            .ok_or_else(|| Error::Blocked(p.display().to_string()))?;
        if !g.files.iter().any(|f| f.path == *p && same(f, g.size)) {
            return Err(Error::Invalid(format!("changed since the scan: {}", p.display())));
        }
        if !g.files.iter().any(|f| !selected.contains(&f.path) && same(f, g.size)) {
            return Err(Error::Blocked(format!("no copy would be left: {}", p.display())));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn finds_real_duplicates_only() {
        let t = tempfile::tempdir().unwrap();
        let d = crate::safety::strip_verbatim(&fs::canonicalize(t.path()).unwrap());
        let big: Vec<u8> = (0..100_000u32).map(|i| i as u8).collect();
        let mut tail = big.clone();
        *tail.last_mut().unwrap() ^= 1; // same size, same head, different end
        fs::create_dir(d.join("s")).unwrap();
        fs::write(d.join("a"), &big).unwrap();
        fs::write(d.join("s/b"), &big).unwrap();
        fs::write(d.join("c"), &tail).unwrap();
        fs::hard_link(d.join("a"), d.join("hard")).unwrap();
        fs::write(d.join("empty1"), "").unwrap();
        fs::write(d.join("empty2"), "").unwrap();
        let g = find(&[d.clone(), d.join("s")], 0, &Guard::new(&[]), &Ctx::quiet()).unwrap();
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].files.len(), 2, "a hard link is not a copy");
        let paths: Vec<PathBuf> = g[0].files.iter().map(|f| f.path.clone()).collect();
        assert!(validate(&g, &paths).is_err(), "one copy must stay");
        assert!(validate(&g, &paths[..1]).is_ok());
        assert!(validate(&g, &[d.join("c")]).is_err(), "not part of the result");
        fs::remove_file(&paths[1]).unwrap();
        assert!(validate(&g, &paths[..1]).is_err(), "the other copy is gone");
    }
}
