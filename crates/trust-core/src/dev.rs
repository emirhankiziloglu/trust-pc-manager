//! Build output and dependencies inside project folders. A name alone is never enough:
//! `target` only counts next to a Cargo.toml or pom.xml.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::safety::{Guard, Policy, is_link_or_cloud};
use crate::util::to_ms;
use crate::{Ctx, Error, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Artifact {
    pub path: PathBuf,
    pub kind: String,
    pub size: u64,
    /// Last change of the project's own files.
    pub used: u64,
}

struct Def {
    dir: &'static str,
    kind: &'static str,
    /// One of these must be next to the folder. Empty: the name is unambiguous.
    beside: &'static [&'static str],
    /// This must be inside the folder.
    inside: Option<&'static str>,
}

const fn def(dir: &'static str, kind: &'static str, beside: &'static [&'static str], inside: Option<&'static str>) -> Def {
    Def { dir, kind, beside, inside }
}

const DEFS: &[Def] = &[
    def("node_modules", "Node.js", &["package.json"], None),
    def(".next", "Next.js", &["package.json"], None),
    def(".nuxt", "Nuxt", &["package.json"], None),
    def(".turbo", "Turborepo", &["package.json"], None),
    def(".parcel-cache", "Parcel", &["package.json"], None),
    def("target", "Rust", &["Cargo.toml"], None),
    def("target", "Maven", &["pom.xml"], None),
    def("obj", ".NET", &["*.csproj", "*.fsproj", "*.vbproj"], None),
    def("bin", ".NET", &["*.csproj", "*.fsproj", "*.vbproj"], None),
    def("build", "Gradle", &["build.gradle", "build.gradle.kts"], None),
    def(".gradle", "Gradle", &["build.gradle", "build.gradle.kts", "settings.gradle", "settings.gradle.kts"], None),
    def(".dart_tool", "Flutter", &["pubspec.yaml"], None),
    def("build", "Flutter", &["pubspec.yaml"], None),
    def(".venv", "Python venv", &["requirements.txt", "pyproject.toml", "Pipfile", "setup.py"], Some("pyvenv.cfg")),
    def("venv", "Python venv", &["requirements.txt", "pyproject.toml", "Pipfile", "setup.py"], Some("pyvenv.cfg")),
    def("__pycache__", "Python", &[], None),
    def(".pytest_cache", "Python", &[], None),
    def(".mypy_cache", "Python", &[], None),
    def(".ruff_cache", "Python", &[], None),
];

/// The kind of artifact this folder is, or `None`.
pub fn classify(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let mut candidates = DEFS.iter().filter(|d| d.dir == name).peekable();
    candidates.peek()?;
    let parent = path.parent()?;
    let siblings: Vec<String> = std::fs::read_dir(parent)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    candidates
        .find(|d| {
            (d.beside.is_empty() || d.beside.iter().any(|b| siblings.iter().any(|s| crate::util::glob(b, s))))
                && d.inside.is_none_or(|i| path.join(i).is_file())
        })
        .map(|d| d.kind)
}

fn walk(dir: &Path, depth: u32, guard: &Guard, ctx: &Ctx) -> Vec<Artifact> {
    if ctx.cancelled() || depth > 24 {
        return vec![];
    }
    let mut out = vec![];
    let mut subs = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        if !m.is_dir() || is_link_or_cloud(&m) {
            continue;
        }
        let path = e.path();
        if let Some(kind) = classify(&path) {
            if guard.check(&path, Policy::UserPicked).is_ok() {
                let size = crate::disk::folder_size(&path, ctx).unwrap_or(0);
                if size > 0 {
                    ctx.message(path.display().to_string());
                    out.push(Artifact { kind: kind.into(), size, used: last_used(dir), path });
                }
            }
        } else if !matches!(e.file_name().to_string_lossy().to_lowercase().as_str(), "node_modules" | ".git" | "$recycle.bin" | "appdata" | "windows") {
            subs.push(path);
        }
    }
    out.extend(subs.into_par_iter().flat_map_iter(|d| walk(&d, depth + 1, guard, ctx)).collect::<Vec<_>>());
    out
}

fn last_used(project: &Path) -> u64 {
    std::fs::read_dir(project)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok().filter(|m| m.is_file()))
        .filter_map(|m| m.modified().ok().map(to_ms))
        .max()
        .unwrap_or(0)
}

pub fn scan(root: &Path, guard: &Guard, ctx: &Ctx) -> Result<Vec<Artifact>> {
    if !root.is_absolute() || !root.is_dir() {
        return Err(Error::NotFound(root.display().to_string()));
    }
    let mut out = walk(root, 0, guard, ctx);
    ctx.check()?;
    out.sort_by_key(|a| std::cmp::Reverse(a.size));
    Ok(out)
}

/// Deleted for good: these folders are rebuilt by the project's own tools.
pub fn remove(path: &Path, guard: &Guard) -> Result<()> {
    guard.check(path, Policy::UserPicked)?;
    if classify(path).is_none() || is_link_or_cloud(&std::fs::symlink_metadata(path)?) {
        return Err(Error::Blocked(path.display().to_string()));
    }
    Ok(std::fs::remove_dir_all(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_folders_with_a_project_file_count() {
        let t = tempfile::tempdir().unwrap();
        let d = crate::safety::strip_verbatim(&fs::canonicalize(t.path()).unwrap());
        for p in ["app/node_modules/x/node_modules", "rust/target", "photos/target", "docs/build", "net/bin", "py/venv"] {
            fs::create_dir_all(d.join(p)).unwrap();
            fs::write(d.join(p).join("f"), "12345").unwrap();
        }
        fs::write(d.join("app/package.json"), "{}").unwrap();
        fs::write(d.join("rust/Cargo.toml"), "").unwrap();
        fs::write(d.join("net/a.csproj"), "").unwrap();
        fs::write(d.join("py/requirements.txt"), "").unwrap(); // venv without pyvenv.cfg
        let g = Guard::new(&[]);
        let mut kinds: Vec<String> = scan(&d, &g, &Ctx::quiet()).unwrap().into_iter().map(|a| a.kind).collect();
        kinds.sort();
        assert_eq!(kinds, [".NET", "Node.js", "Rust"]);
        assert!(remove(&d.join("photos/target"), &g).is_err());
        remove(&d.join("rust/target"), &g).unwrap();
        assert!(!d.join("rust/target").exists() && d.join("rust/Cargo.toml").exists());
    }
}
