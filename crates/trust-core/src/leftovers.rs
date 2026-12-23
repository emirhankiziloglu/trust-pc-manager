//! What an uninstalled program left behind. Only suggests; certain matches are ticked, others not.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use winreg::enums::*;

use crate::apps::App;
use crate::registry::{self, Hive, KeyTree};
use crate::safety::{Guard, Policy, is_inside, is_link_or_cloud, is_shared_name, same_path};
use crate::util::env_path;
use crate::{Ctx, Error, Result, recycle};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Leftover {
    /// A folder path, or `HKCU\Software\...`.
    pub path: String,
    pub registry: bool,
    pub size: u64,
    /// Name matches exactly. Everything else is only "possibly" related.
    pub sure: bool,
    pub admin: bool,
}

/// "7-Zip 24.08 (x64)" → "7zip". Too short or too general names give `None`.
pub fn simplify(name: &str) -> Option<String> {
    let mut out = String::new();
    for word in name.split([' ', '(', ')', '_', ',']) {
        let w = word.to_lowercase();
        let version = w.trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit())
            && w.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'v' | '-'));
        if version || matches!(w.as_str(), "x64" | "x86" | "64-bit" | "32-bit" | "bit" | "user" | "version" | "beta") {
            if out.is_empty() { continue } else { break }
        }
        out.extend(w.chars().filter(|c| c.is_alphanumeric()));
    }
    const GENERAL: &[&str] = &["microsoft", "windows", "google", "adobe", "update", "launcher", "setup", "driver", "tools", "game", "games"];
    (out.chars().count() >= 4 && !GENERAL.contains(&out.as_str())).then_some(out)
}

#[derive(PartialEq)]
enum Match {
    No,
    Maybe,
    Exact,
}

fn compare(folder: &str, app: &str) -> Match {
    match simplify(folder) {
        Some(f) if f == app => Match::Exact,
        Some(f) if f.len() >= 5 && app.len() >= 5 && (f.starts_with(app) || app.starts_with(&f)) => Match::Maybe,
        _ => Match::No,
    }
}

fn in_use(dir: &Path, exes: &[PathBuf]) -> bool {
    exes.iter().any(|e| is_inside(e, dir))
}

fn running_exes() -> Vec<PathBuf> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut s = System::new();
    let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always);
    s.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    s.processes().values().filter_map(|p| p.exe().map(Into::into)).collect()
}

fn needs_admin(path: &Path) -> bool {
    ["ProgramFiles", "ProgramFiles(x86)", "ProgramData"].iter().filter_map(|n| env_path(n)).any(|r| is_inside(path, &r))
}

/// `app` was read before the uninstall, `others` is what is installed now.
pub fn find(app: &App, others: &[App], guard: &Guard, ctx: &Ctx) -> Result<Vec<Leftover>> {
    let roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramData", "LOCALAPPDATA", "APPDATA"]
        .iter()
        .filter_map(|n| env_path(n))
        .chain(env_path("LOCALAPPDATA").map(|p| p.join("Programs")))
        .chain(env_path("USERPROFILE").map(|p| p.join(r"AppData\LocalLow")))
        .collect();
    find_in(&roots, app, others, guard, ctx)
}

fn find_in(roots: &[PathBuf], app: &App, others: &[App], guard: &Guard, ctx: &Ctx) -> Result<Vec<Leftover>> {
    let Some(name) = simplify(&app.name) else { return Ok(vec![]) };
    let publisher = simplify(&app.publisher);
    let exes = running_exes();
    let mut found: Vec<(PathBuf, bool)> = vec![];

    let children = |dir: &Path| -> Vec<(String, PathBuf)> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.metadata().is_ok_and(|m| m.is_dir() && !is_link_or_cloud(&m)))
            .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
            .collect()
    };
    for root in roots {
        ctx.check()?;
        for (folder, path) in children(root) {
            if is_shared_name(&path) {
                continue;
            }
            match compare(&folder, &name) {
                Match::Exact => found.push((path, true)),
                Match::Maybe => found.push((path, false)),
                Match::No if publisher.is_some() && simplify(&folder) == publisher => {
                    for (sub, p) in children(&path) {
                        match compare(&sub, &name) {
                            Match::Exact => found.push((p, true)),
                            Match::Maybe => found.push((p, false)),
                            Match::No => {}
                        }
                    }
                }
                Match::No => {}
            }
        }
    }
    if let Some(l) = app.location.as_ref().filter(|l| l.is_dir() && !app.store) {
        let folder = l.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !found.iter().any(|(p, _)| same_path(p, l)) {
            // Installers sometimes register a whole "Games" folder: only an equal name is certain.
            found.push((l.clone(), compare(&folder, &name) == Match::Exact));
        }
    }

    let mut out = vec![];
    for (path, sure) in found {
        let policy = if roots.iter().any(|r| is_inside(&path, r)) { Policy::Leftover } else { Policy::UserPicked };
        let shared = others.iter().filter_map(|a| a.location.as_ref()).any(|l| is_inside(l, &path) || is_inside(&path, l));
        // Another installed program with the same simplified name still uses these folders.
        let twin = others.iter().any(|a| a.id != app.id && simplify(&a.name).as_ref() == Some(&name));
        if guard.check(&path, policy).is_err() || shared || twin || in_use(&path, &exes) {
            continue;
        }
        out.push(Leftover {
            size: crate::disk::folder_size(&path, ctx)?,
            admin: needs_admin(&path),
            path: path.display().to_string(),
            registry: false,
            sure,
        });
    }
    out.extend(registry_keys(&name, publisher.as_deref()));
    Ok(out)
}

fn registry_keys(name: &str, publisher: Option<&str>) -> Vec<Leftover> {
    let mut out = vec![];
    let flags = KEY_READ | KEY_WOW64_64KEY;
    let Ok(software) = Hive::Hkcu.key().open_subkey_with_flags("Software", flags) else { return out };
    let mut add = |path: String| {
        out.push(Leftover { path: format!(r"HKCU\{path}"), registry: true, size: 0, sure: true, admin: false })
    };
    for k in software.enum_keys().flatten() {
        if is_shared_name(Path::new(&k)) || matches!(k.to_lowercase().as_str(), "classes" | "policies" | "registeredapplications" | "clients") {
            continue;
        }
        let s = simplify(&k);
        if s.as_deref() == Some(name) {
            add(format!(r"Software\{k}"));
        } else if s.is_some() && s.as_deref() == publisher {
            let Ok(p) = software.open_subkey_with_flags(&k, flags) else { continue };
            for sub in p.enum_keys().flatten().filter(|s| simplify(s).as_deref() == Some(name)) {
                add(format!(r"Software\{k}\{sub}"));
            }
        }
    }
    out
}

/// To the Recycle Bin. Everything is checked again: this also runs in the elevated helper,
/// which must not trust the list it gets.
pub fn remove_folders(paths: &[PathBuf], guard: &Guard) -> Result<Vec<PathBuf>> {
    let exes = running_exes();
    let installed = crate::apps::list();
    for p in paths {
        let used = installed.iter().filter_map(|a| a.location.as_ref()).any(|l| is_inside(l, p) || is_inside(p, l));
        if used || in_use(p, &exes) {
            return Err(Error::Blocked(p.display().to_string()));
        }
        let policy = if guard.check(p, Policy::Leftover).is_ok() { Policy::Leftover } else { Policy::UserPicked };
        guard.check(p, policy)?;
    }
    recycle::send(paths)
}

/// Exports a key, then removes it. The export goes into the history.
pub fn remove_key(path: &str) -> Result<(Hive, KeyTree)> {
    let sub = path.strip_prefix(r"HKCU\").ok_or_else(|| Error::Blocked(path.into()))?;
    let mut parts = sub.split('\\');
    let ok = parts.next().is_some_and(|p| p.eq_ignore_ascii_case("software"))
        && (1..=2).contains(&parts.clone().count())
        && parts.next().is_some_and(|p| !is_shared_name(Path::new(p)));
    if !ok {
        return Err(Error::Blocked(path.into()));
    }
    let tree = registry::export_tree(Hive::Hkcu, sub)?;
    registry::delete_tree(Hive::Hkcu, sub)?;
    Ok((Hive::Hkcu, tree))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_simplified() {
        assert_eq!(simplify("7-Zip 24.08 (x64)").as_deref(), Some("7zip"));
        assert_eq!(simplify("Mozilla Firefox (x64 en-US)").as_deref(), Some("mozillafirefox"));
        assert_eq!(simplify("FanControl").as_deref(), Some("fancontrol"));
        assert_eq!(simplify("Microsoft"), None);
        assert_eq!(simplify("VLC"), None);
    }

    #[test]
    fn similar_names_are_never_certain() {
        assert!(compare("FanControl", "fancontrol") == Match::Exact);
        assert!(compare("FanControl Pro", "fancontrol") == Match::Maybe);
        assert!(compare("Fan", "fancontrol") == Match::No);
    }

    #[test]
    fn finds_and_restores_a_leftover_folder() {
        let id = format!("TRustLeftoverTest{}x", std::process::id());
        // Own root: packaged (MSIX) shells redirect the real AppData.
        let tmp = tempfile::tempdir().unwrap();
        let root = crate::safety::strip_verbatim(&std::fs::canonicalize(tmp.path()).unwrap());
        let roots = [root.clone()];
        let dir = root.join(&id);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data/f.bin"), [0u8; 100]).unwrap();
        let app = App {
            id: "hkcu|x".into(), name: id.clone(), publisher: "".into(), version: "".into(), size: 0,
            installed: "".into(), location: None, store: false, machine: false,
        };
        let g = Guard::new(&[]).with_leftover_root(&root);
        let l = find_in(&roots, &app, &[], &g, &Ctx::quiet()).unwrap();
        assert!(l.iter().any(|x| x.sure && x.size == 100 && !x.admin), "{l:?}");
        let t = crate::util::now_ms();
        remove_folders(std::slice::from_ref(&dir), &g).unwrap();
        assert!(!dir.exists());
        // Another program that lives there protects the folder.
        assert!(recycle::restore(std::slice::from_ref(&dir), t).unwrap().is_empty());
        let back = dir.join("data/f.bin").exists();
        let other = App { location: Some(dir.join("data")), id: "hkcu|y".into(), name: "Other thing".into(), ..app.clone() };
        let blocked = find_in(&roots, &app, &[other], &g, &Ctx::quiet()).unwrap();
        assert!(back);
        assert!(!blocked.iter().any(|x| !x.registry));
    }

    #[test]
    fn keys_outside_software_are_refused() {
        for k in [r"HKLM\Software\X", r"HKCU\Software", r"HKCU\Environment\X", r"HKCU\Software\Microsoft\Windows", r"HKCU\Software\A\B\C"] {
            assert!(matches!(remove_key(k), Err(Error::Blocked(_))), "{k}");
        }
    }
}
