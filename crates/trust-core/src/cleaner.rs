//! Rule-based cleaning. The UI sends rule ids, never paths.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::fs::{self, DirEntry, Metadata};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use crate::safety::{Guard, Policy, is_link_or_cloud, old_enough};
use crate::util::{Progress, expand_env, from_ms, glob, now_ms};
use crate::{Ctx, Error, Result, recycle, services};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    #[default]
    Files,
    RecycleBin,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Text {
    pub tr: String,
    pub en: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub group: String,
    pub name: Text,
    pub about: Text,
    pub risk: Risk,
    #[serde(default)]
    pub kind: RuleKind,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default = "yes")]
    pub recursive: bool,
    #[serde(default)]
    pub min_age_hours: u64,
    #[serde(default)]
    pub remove_empty_dirs: bool,
    #[serde(default)]
    pub admin: bool,
    #[serde(default)]
    pub skip_if_running: Vec<String>,
    #[serde(default)]
    pub service: Option<String>,
    #[serde(default = "yes")]
    pub default: bool,
}

fn yes() -> bool {
    true
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct File {
        rule: Vec<Rule>,
    }
    toml::from_str::<File>(include_str!("../rules/cleaner.toml")).expect("built-in rules are valid").rule
});

pub fn rules() -> &'static [Rule] {
    &RULES
}

/// Rules a scheduled run may use: low risk, no admin rights, no service, not the Recycle Bin.
pub fn schedulable() -> Vec<&'static Rule> {
    rules()
        .iter()
        .filter(|r| {
            r.risk == Risk::Low && !r.admin && r.service.is_none() && r.kind == RuleKind::Files && r.group != "developer"
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileItem {
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RuleReport {
    pub id: String,
    pub files: u64,
    pub bytes: u64,
    /// The program that has to be closed first.
    pub blocked_by: Option<String>,
    /// Some folders could not be read without administrator rights.
    pub denied: bool,
    /// Largest files, for the preview.
    pub sample: Vec<FileItem>,
}

const SAMPLE: usize = 100;

pub fn running_processes() -> Vec<String> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let mut s = System::new();
    s.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    s.processes().values().map(|p| p.name().to_string_lossy().to_lowercase()).collect()
}

fn blocker(rule: &Rule, running: &[String]) -> Option<String> {
    rule.skip_if_running.iter().find(|n| running.contains(&n.to_lowercase())).cloned()
}

/// Resolves `%VAR%` and `*` folder levels to folders that exist and are not links.
fn roots(pattern: &str) -> Vec<PathBuf> {
    let Ok(full) = expand_env(pattern) else { return vec![] };
    let mut parts = full.split('\\');
    let mut found = vec![PathBuf::from(format!("{}\\", parts.next().unwrap_or_default()))];
    for part in parts.filter(|p| !p.is_empty()) {
        found = found
            .into_iter()
            .flat_map(|base| {
                if part.contains('*') {
                    fs::read_dir(&base)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .filter(|e| glob(part, &e.file_name().to_string_lossy()))
                        .map(|e| e.path())
                        .collect()
                } else {
                    vec![base.join(part)]
                }
            })
            .filter(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !is_link_or_cloud(&m)))
            .collect();
    }
    found
}

struct Walk<'a> {
    rule: &'a Rule,
    guard: &'a Guard,
    ctx: &'a Ctx,
    now: SystemTime,
    /// Files newer than the preview the user confirmed are left alone.
    not_after: Option<SystemTime>,
    denied: bool,
}

impl Walk<'_> {
    fn wanted(&self, name: &str, meta: &Metadata, path: &Path) -> bool {
        meta.is_file()
            && !is_link_or_cloud(meta)
            && (self.rule.include.is_empty() || self.rule.include.iter().any(|p| glob(p, name)))
            && old_enough(meta, self.now, Duration::from_secs(self.rule.min_age_hours * 3600))
            && self.not_after.is_none_or(|t| newest(meta) <= t)
            && self.guard.check_literal(path, Policy::Rule).is_ok()
    }

    /// The root is resolved for real. Below it no link is ever entered, so the cheap check is enough.
    fn root(&mut self, dir: &Path, on_file: &mut dyn FnMut(PathBuf, u64), on_dir: &mut dyn FnMut(&Path)) -> Result<()> {
        // The root itself may be a listed folder (C:\Windows for MEMORY.DMP); its content is what counts.
        if self.guard.check(&dir.join("x"), Policy::Rule).is_err() || resolves_elsewhere(dir) {
            return Ok(());
        }
        self.dir(dir, on_file, on_dir)
    }

    fn dir(&mut self, dir: &Path, on_file: &mut dyn FnMut(PathBuf, u64), on_dir: &mut dyn FnMut(&Path)) -> Result<()> {
        self.ctx.check()?;
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) => {
                self.denied |= e.raw_os_error() == Some(5);
                return Ok(());
            }
        };
        for entry in entries.flatten() {
            let entry: DirEntry = entry;
            let Ok(meta) = entry.metadata() else { continue };
            let path = entry.path();
            if meta.is_dir() {
                if self.rule.recursive && !is_link_or_cloud(&meta) && self.guard.check_literal(&path, Policy::Rule).is_ok() {
                    self.dir(&path, on_file, on_dir)?;
                    if self.rule.remove_empty_dirs
                        && old_enough(&meta, self.now, Duration::from_secs(self.rule.min_age_hours * 3600))
                    {
                        on_dir(&path);
                    }
                }
            } else if self.wanted(&entry.file_name().to_string_lossy(), &meta, &path) {
                on_file(path, meta.len());
            }
        }
        Ok(())
    }
}

/// A junction in a parent folder would make the listed path a different place.
fn resolves_elsewhere(dir: &Path) -> bool {
    dir.ancestors().any(|a| fs::symlink_metadata(a).is_ok_and(|m| is_link_or_cloud(&m)))
}

fn newest(meta: &Metadata) -> SystemTime {
    let m = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    meta.created().map_or(m, |c| c.max(m))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scan {
    /// Pass this to [`clean`]: files that appeared later are not touched.
    pub time: u64,
    pub reports: Vec<RuleReport>,
}

/// Read-only. Rules run in parallel.
pub fn scan(ids: &[String], guard: &Guard, ctx: &Ctx) -> Result<Scan> {
    let running = running_processes();
    let time = now_ms();
    let (items, bytes) = (AtomicU64::new(0), AtomicU64::new(0));
    let reports: Vec<RuleReport> = rules()
        .par_iter()
        .filter(|r| ids.contains(&r.id))
        .map(|rule| {
            let mut rep = RuleReport { id: rule.id.clone(), blocked_by: blocker(rule, &running), ..Default::default() };
            if rule.kind == RuleKind::RecycleBin {
                (rep.files, rep.bytes) = recycle::size().unwrap_or_default();
            } else {
                let mut walk = Walk { rule, guard, ctx, now: SystemTime::now(), not_after: None, denied: false };
                let mut files: Vec<FileItem> = vec![];
                for root in rule.paths.iter().flat_map(|p| roots(p)) {
                    walk.root(&root, &mut |path, size| files.push(FileItem { path, size }), &mut |_| {})?;
                }
                rep.denied = walk.denied;
                rep.files = files.len() as u64;
                rep.bytes = files.iter().map(|f| f.size).sum();
                files.sort_by_key(|f| std::cmp::Reverse(f.size));
                files.truncate(SAMPLE);
                rep.sample = files;
            }
            ctx.report(Progress {
                percent: None,
                message: rule.id.clone(),
                items: items.fetch_add(rep.files, Ordering::Relaxed) + rep.files,
                bytes: bytes.fetch_add(rep.bytes, Ordering::Relaxed) + rep.bytes,
                ..Default::default()
            });
            Ok(rep)
        })
        .collect::<Result<_>>()?;
    Ok(Scan { time, reports })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CleanReport {
    pub files: u64,
    pub bytes: u64,
    /// Locked or refused files. They stay where they are.
    pub skipped: u64,
    /// Rules that did not run, with the reason: a program name or an error.
    pub not_run: Vec<(String, String)>,
    /// Sent to the Recycle Bin instead of deleted.
    pub recycled: Vec<PathBuf>,
}

impl CleanReport {
    pub fn merge(&mut self, other: CleanReport) {
        self.files += other.files;
        self.bytes += other.bytes;
        self.skipped += other.skipped;
        self.not_run.extend(other.not_run);
        self.recycled.extend(other.recycled);
    }
}

pub struct CleanOptions {
    pub scanned_at: u64,
    pub recycle: bool,
}

pub fn clean(ids: &[String], opt: &CleanOptions, guard: &Guard, ctx: &Ctx) -> Result<CleanReport> {
    let running = running_processes();
    let mut total = CleanReport::default();
    for rule in rules().iter().filter(|r| ids.contains(&r.id)) {
        // A cancel still returns what was done so far, so the history stays true.
        if ctx.cancelled() {
            break;
        }
        if let Some(app) = blocker(rule, &running) {
            total.not_run.push((rule.id.clone(), app));
            continue;
        }
        let (files, bytes) = (total.files, total.bytes);
        let result = run_rule(rule, opt, guard, ctx, &mut |f, b| {
            ctx.report(Progress {
                percent: None,
                message: rule.id.clone(),
                items: files + f,
                bytes: bytes + b,
                ..Default::default()
            })
        });
        match result {
            Ok(r) => total.merge(r),
            Err(e) => total.not_run.push((rule.id.clone(), e.to_string())),
        }
    }
    Ok(total)
}

fn run_rule(rule: &Rule, opt: &CleanOptions, guard: &Guard, ctx: &Ctx, tick: &mut dyn FnMut(u64, u64)) -> Result<CleanReport> {
    if rule.kind == RuleKind::RecycleBin {
        let (files, bytes) = recycle::size()?;
        recycle::empty()?;
        return Ok(CleanReport { files, bytes, ..Default::default() });
    }
    // Stopped only for the time of the cleaning, started again only if it ran before.
    let _paused = match &rule.service {
        Some(name) => Some(services::Paused::new(name)?),
        None => None,
    };
    let mut out = CleanReport::default();
    let mut files = vec![];
    let mut dirs = vec![];
    let mut walk = Walk {
        rule,
        guard,
        ctx,
        now: SystemTime::now(),
        not_after: Some(from_ms(opt.scanned_at)),
        denied: false,
    };
    for root in rule.paths.iter().flat_map(|p| roots(p)) {
        match walk.root(&root, &mut |p, s| files.push(FileItem { path: p, size: s }), &mut |d| dirs.push(d.to_path_buf())) {
            Err(Error::Cancelled) => return Ok(out),
            r => r?,
        }
    }
    if opt.recycle {
        for chunk in files.chunks(200) {
            if ctx.cancelled() {
                return Ok(out);
            }
            let paths: Vec<PathBuf> = chunk.iter().map(|f| f.path.clone()).collect();
            let gone = recycle::send(&paths)?;
            for f in chunk {
                if gone.contains(&f.path) {
                    out.files += 1;
                    out.bytes += f.size;
                } else {
                    out.skipped += 1;
                }
            }
            out.recycled.extend(gone);
            tick(out.files, out.bytes);
        }
    } else {
        for (i, f) in files.iter().enumerate() {
            if ctx.cancelled() {
                return Ok(out);
            }
            match remove_file(&f.path) {
                Ok(()) => {
                    out.files += 1;
                    out.bytes += f.size;
                }
                Err(_) => out.skipped += 1,
            }
            if i % 256 == 0 {
                tick(out.files, out.bytes);
            }
        }
    }
    // Children were listed before their parents; remove_dir refuses folders that are not empty.
    for d in dirs {
        if guard.check(&d, Policy::Rule).is_ok() {
            let _ = fs::remove_dir(&d);
        }
    }
    tick(out.files, out.bytes);
    Ok(out)
}

/// Re-checks for a link right before deleting. Read-only cache files (cargo, git) are cleared first.
fn remove_file(path: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if is_link_or_cloud(&meta) || !meta.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    match fs::remove_file(path) {
        Err(e) if e.raw_os_error() == Some(5) && meta.permissions().readonly() => {
            let mut p = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            fs::set_permissions(path, p)?;
            fs::remove_file(path)
        }
        r => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;

    fn long_temp() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let p = crate::safety::strip_verbatim(&fs::canonicalize(t.path()).unwrap());
        (t, p)
    }
    fn rule(root: &Path) -> Rule {
        Rule {
            id: "t".into(),
            group: "system".into(),
            name: Text { tr: "".into(), en: "".into() },
            about: Text { tr: "".into(), en: "".into() },
            risk: Risk::Low,
            kind: RuleKind::Files,
            paths: vec![root.display().to_string()],
            include: vec![],
            recursive: true,
            min_age_hours: 0,
            remove_empty_dirs: true,
            admin: false,
            skip_if_running: vec![],
            service: None,
            default: true,
        }
    }
    fn run(r: &Rule, at: u64, guard: &Guard) -> CleanReport {
        run_rule(r, &CleanOptions { scanned_at: at, recycle: false }, guard, &Ctx::quiet(), &mut |_, _| {}).unwrap()
    }

    #[test]
    fn built_in_rules_are_sound() {
        let mut ids = std::collections::HashSet::new();
        for r in rules() {
            assert!(ids.insert(&r.id), "duplicate {}", r.id);
            assert!(["system", "browser", "apps", "update", "recycle", "developer"].contains(&r.group.as_str()));
            assert_eq!(r.paths.is_empty(), r.kind == RuleKind::RecycleBin, "{}", r.id);
            if r.risk != Risk::Low {
                assert!(!r.default, "{} is risky and must not be ticked", r.id);
            }
            for p in &r.paths {
                assert!(p.starts_with('%') && !p.contains(".."), "{p}");
                let machine = p.starts_with("%SystemRoot%") || p.starts_with("%ProgramData%");
                assert_eq!(machine, r.admin, "{}: admin flag does not match {p}", r.id);
                // Site and app data must never be listed as cache.
                for bad in ["IndexedDB", "Local Storage", "Cookies", "Login Data", "Sessions"] {
                    assert!(!p.contains(bad), "{p}");
                }
            }
        }
        assert!(schedulable().iter().all(|r| !r.admin && r.risk == Risk::Low));
    }

    #[test]
    fn cleans_matches_and_leaves_the_rest() {
        let (_t, dir) = long_temp();
        fs::create_dir_all(dir.join("sub/deep")).unwrap();
        fs::write(dir.join("a.tmp"), "12345").unwrap();
        fs::write(dir.join("sub/deep/b.tmp"), "123").unwrap();
        fs::write(dir.join("keep.txt"), "x").unwrap();
        let mut r = rule(&dir);
        r.include = vec!["*.tmp".into()];
        let rep = run(&r, now_ms() + 1000, &Guard::new(&[]));
        assert_eq!((rep.files, rep.bytes, rep.skipped), (2, 8, 0));
        assert!(dir.join("keep.txt").exists());
        assert!(!dir.join("sub").exists(), "empty folders are removed");
        assert!(dir.exists(), "the root itself stays");
    }

    #[test]
    fn young_locked_protected_and_unpreviewed_files_stay() {
        use std::os::windows::fs::OpenOptionsExt;
        let (_t, dir) = long_temp();
        fs::write(dir.join("a"), "x").unwrap();
        let mut old = rule(&dir);
        old.min_age_hours = 24;
        assert_eq!(run(&old, now_ms() + 1000, &Guard::new(&[])).files, 0);
        // Created after the preview.
        assert_eq!(run(&rule(&dir), now_ms() - 60_000, &Guard::new(&[])).files, 0);
        // Folder protected by the user.
        assert_eq!(run(&rule(&dir), now_ms() + 1000, &Guard::new(std::slice::from_ref(&dir))).files, 0);
        // Open without sharing.
        let lock = File::options().read(true).share_mode(0).open(dir.join("a")).unwrap();
        let rep = run(&rule(&dir), now_ms() + 1000, &Guard::new(&[]));
        assert_eq!((rep.files, rep.skipped), (0, 1));
        drop(lock);
        assert!(dir.join("a").exists());
    }

    #[test]
    fn junction_content_is_never_reached() {
        let (_t, dir) = long_temp();
        let outside = dir.join("outside");
        let root = dir.join("cache");
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::write(outside.join("precious"), "x").unwrap();
        crate::cmd::run(
            &crate::util::system32("cmd.exe"),
            &["/c", "mklink", "/J", &root.join("j").display().to_string(), &outside.display().to_string()],
            crate::cmd::Encoding::Oem,
        )
        .unwrap();
        assert!(root.join("j").join("precious").exists());
        assert_eq!(run(&rule(&root), now_ms() + 1000, &Guard::new(&[])).files, 0);
        assert!(outside.join("precious").exists());
    }

    #[test]
    fn star_expands_one_level() {
        let (_t, dir) = long_temp();
        fs::create_dir_all(dir.join("p1/Cache")).unwrap();
        fs::create_dir_all(dir.join("p2/Cache")).unwrap();
        fs::create_dir_all(dir.join("p3/Other")).unwrap();
        assert_eq!(roots(&format!(r"{}\*\Cache", dir.display())).len(), 2);
        assert!(roots(r"%TRUST_NOPE%\x").is_empty());
    }

    #[test]
    fn running_program_blocks_its_rule() {
        let mut r = rule(Path::new(r"C:\x"));
        r.skip_if_running = vec!["Chrome.exe".into()];
        assert!(blocker(&r, &["chrome.exe".into()]).is_some());
        assert!(blocker(&r, &["other.exe".into()]).is_none());
    }
}
