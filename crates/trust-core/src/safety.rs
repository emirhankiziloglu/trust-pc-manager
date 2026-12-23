//! The last gate before anything is deleted. It knows nothing about rules on purpose:
//! a mistake in a rule or in the UI still ends here.

use std::fs::Metadata;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::{Duration, SystemTime};

use crate::util::{env_path, system_root};
use crate::{Error, Result};

const REPARSE_POINT: u32 = 0x400;
const OFFLINE: u32 = 0x1000;
const RECALL_ON_OPEN: u32 = 0x4_0000;
const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;

/// Symlinks, junctions, mount points and cloud-only files. `meta` must come from
/// `symlink_metadata` or `DirEntry::metadata`, which do not follow links.
pub fn is_link_or_cloud(meta: &Metadata) -> bool {
    meta.file_attributes() & (REPARSE_POINT | OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

/// Age counts from the newer of "created" and "modified". Unknown or future times count as new.
pub fn old_enough(meta: &Metadata, now: SystemTime, min_age: Duration) -> bool {
    let newest = match (meta.created().ok(), meta.modified().ok()) {
        (Some(c), Some(m)) => c.max(m),
        (Some(t), None) | (None, Some(t)) => t,
        (None, None) => return false,
    };
    now.duration_since(newest).unwrap_or(Duration::ZERO) >= min_age
}

/// What kind of deletion is being checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    /// Files matched by a built-in cleaning rule.
    Rule,
    /// Files the user picked in the disk or duplicate tools.
    UserPicked,
    /// Folders left behind by an uninstalled program.
    Leftover,
}

/// Lowercase components, computed once: a scan checks tens of thousands of paths.
type Key = Vec<String>;

#[derive(Debug, Clone)]
pub struct Guard {
    /// Nothing inside these, whatever the policy.
    always: Vec<Key>,
    /// Extra trees per policy.
    rule: Vec<Key>,
    picked: Vec<Key>,
    /// The folders themselves (their content may be fine).
    exact: Vec<Key>,
    /// Folders a leftover must live directly in (or one level below, under a publisher folder).
    leftover_roots: Vec<Key>,
    protected: Vec<Key>,
}

impl Guard {
    pub fn new(protected: &[PathBuf]) -> Self {
        let win = system_root();
        let profile = env_path("USERPROFILE").unwrap_or_default();
        let get = |n: &str| env_path(n).into_iter();
        let program_files: Vec<PathBuf> =
            get("ProgramFiles").chain(get("ProgramFiles(x86)")).chain(get("ProgramW6432")).collect();
        let program_data: Vec<PathBuf> = get("ProgramData").collect();
        let app_data: Vec<PathBuf> = get("LOCALAPPDATA").chain(get("APPDATA")).collect();
        let personal: Vec<PathBuf> = known_folders(&profile);

        let mut always: Vec<PathBuf> = [
            "System32", "SysWOW64", "WinSxS", "Boot", "Prefetch", "Fonts", "servicing", "SystemApps", "assembly",
            "INF", "Installer", "Microsoft.NET", "Resources",
        ]
        .iter()
        .map(|d| win.join(d))
        .collect();
        always.extend([profile.join(".ssh"), profile.join(".gnupg")]);
        always.extend(program_files.iter().map(|p| p.join("WindowsApps")));
        always.push(crate::util::data_dir());

        let mut rule = personal.clone();
        rule.extend(program_files.iter().cloned());

        let mut picked = vec![win.clone()];
        picked.extend(program_files.iter().cloned());
        picked.extend(program_data.iter().cloned());

        let mut exact = vec![win, profile.clone(), profile.join("AppData"), profile.join(r"AppData\LocalLow")];
        exact.extend(program_files.iter().cloned());
        exact.extend(program_data.iter().cloned());
        exact.extend(app_data.iter().cloned());
        exact.extend(personal);

        let mut leftover_roots = program_files;
        leftover_roots.extend(program_data);
        leftover_roots.extend(app_data.iter().cloned());
        leftover_roots.push(profile.join(r"AppData\LocalLow"));
        if let Some(l) = env_path("LOCALAPPDATA") {
            leftover_roots.push(l.join("Programs"));
        }
        let keys = |v: Vec<PathBuf>| v.iter().filter(|p| p.is_absolute()).map(|p| key(p)).collect();
        Self {
            always: keys(always),
            rule: keys(rule),
            picked: keys(picked),
            exact: keys(exact),
            leftover_roots: keys(leftover_roots),
            protected: keys(protected.to_vec()),
        }
    }

    #[cfg(test)]
    pub fn with_leftover_root(mut self, root: &Path) -> Self {
        self.leftover_roots.push(key(root));
        self
    }

    /// Checks the path as written and as it really resolves, so 8.3 names or a junction in a
    /// parent folder cannot smuggle a target past the lists.
    pub fn check(&self, path: &Path, policy: Policy) -> Result<()> {
        self.check_literal(path, policy)?;
        if let Ok(real) = std::fs::canonicalize(path) {
            let real = strip_verbatim(&real);
            if !same_path(&real, path) {
                self.check_literal(&real, policy)?;
            }
        }
        Ok(())
    }

    /// Check without resolving links. Only for paths below a folder that passed [`Guard::check`].
    pub fn check_literal(&self, path: &Path, policy: Policy) -> Result<()> {
        let blocked = |why: &str| Err(Error::Blocked(format!("{why}: {}", path.display())));
        let mut parts = path.components();
        match parts.next() {
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)) => {}
            _ => return blocked("not a local drive path"),
        }
        if !matches!(parts.next(), Some(Component::RootDir)) {
            return blocked("relative path");
        }
        let rest: Vec<Component> = parts.collect();
        if rest.is_empty() {
            return blocked("drive root");
        }
        if rest.iter().any(|c| !matches!(c, Component::Normal(_))) || path.to_string_lossy().contains(r"\.\") {
            return blocked("path is not plain");
        }
        let first = rest[0].as_os_str().to_string_lossy().to_lowercase();
        if matches!(first.as_str(), "$recycle.bin" | "system volume information" | "recovery" | "boot" | "efi") {
            return blocked("system folder");
        }
        let me = key(path);
        if self.exact.contains(&me) {
            return blocked("protected folder");
        }
        let inside = |list: &[Key]| list.iter().any(|b| starts_with(&me, b));
        if inside(&self.always) || inside(&self.protected) {
            return blocked("protected folder");
        }
        // Deleting a parent of something protected is the same as deleting it.
        let contains = |list: &[Key]| list.iter().any(|b| starts_with(b, &me));
        if contains(&self.always) || contains(&self.protected) || contains(&self.exact) {
            return blocked("contains a protected folder");
        }
        match policy {
            Policy::Rule if inside(&self.rule) => blocked("personal or program folder"),
            Policy::UserPicked if inside(&self.picked) => blocked("system or program folder"),
            Policy::UserPicked if rest.len() == 1 && !path.is_dir() => blocked("file in the drive root"),
            Policy::UserPicked if is_profile_hive(path) => blocked("user profile data"),
            Policy::Leftover => {
                let depth = self
                    .leftover_roots
                    .iter()
                    .filter(|r| starts_with(&me, r))
                    .map(|r| me.len() - r.len())
                    .min();
                match depth {
                    Some(1) | Some(2) if !is_shared_name(path) => Ok(()),
                    _ => blocked("not a program data folder"),
                }
            }
            _ => Ok(()),
        }
    }
}

/// Folder names that belong to Windows or to many programs at once.
pub fn is_shared_name(path: &Path) -> bool {
    const SHARED: &[&str] = &[
        "microsoft", "windows", "common files", "packages", "programs", "temp", "windows defender", "windows nt",
        "windowsapps", "windowspowershell", "internet explorer", "modifiablewindowsapps", "package cache",
        "microsoft.net", "reference assemblies", "msbuild", "dotnet", "nvidia corporation", "intel", "amd",
        "windows mail", "windows media player", "windows photo viewer", "windows sidebar", "comms",
        "connecteddevicesplatform", "virtualstore", "publishers", "start menu", "desktop", "documents", "templates",
        "ssh", "usoshared", "usoprivate", "regid.1991-06.com.microsoft", "softwaredistribution", "d3dscache",
        "crashdumps", "microsoft shared", "microsoft onedrive", "application data", "trustpcmanager",
    ];
    path.file_name().is_none_or(|n| SHARED.contains(&n.to_string_lossy().to_lowercase().as_str()))
}

fn is_profile_hive(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("ntuser."))
}

fn known_folders(profile: &Path) -> Vec<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::*;
    let mut out: Vec<PathBuf> =
        ["Documents", "Desktop", "Pictures", "Videos", "Music", "Downloads", "OneDrive", "Saved Games"]
            .iter()
            .map(|d| profile.join(d))
            .collect();
    // The real locations too: these folders are often redirected to another drive or OneDrive.
    for id in [
        &FOLDERID_Documents,
        &FOLDERID_Desktop,
        &FOLDERID_Pictures,
        &FOLDERID_Videos,
        &FOLDERID_Music,
        &FOLDERID_Downloads,
        &FOLDERID_SavedGames,
        &FOLDERID_SkyDrive,
    ] {
        unsafe {
            if let Ok(p) = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) {
                if let Ok(s) = p.to_string() {
                    out.push(PathBuf::from(s));
                }
                CoTaskMemFree(Some(p.0 as *const _));
            }
        }
    }
    out
}

pub fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p.to_path_buf(),
    }
}

fn key(p: &Path) -> Key {
    p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect()
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

/// `path` is `base` or below it, compared per component and without case.
pub fn is_inside(path: &Path, base: &Path) -> bool {
    starts_with(&key(path), &key(base))
}

fn starts_with(path: &[String], base: &[String]) -> bool {
    !base.is_empty() && path.len() >= base.len() && path[..base.len()] == base[..]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Guard {
        Guard::new(&[PathBuf::from(r"D:\Keep")])
    }
    fn blocked(p: &str, policy: Policy) -> bool {
        guard().check(Path::new(p), policy).is_err()
    }

    #[test]
    fn system_places_are_blocked_for_every_policy() {
        for policy in [Policy::Rule, Policy::UserPicked, Policy::Leftover] {
            for p in [
                r"C:\",
                r"C:\Windows",
                r"C:\Windows\System32\drivers\etc\hosts",
                r"c:\WINDOWS\system32\x.dll",
                r"C:\Windows\WinSxS\a",
                r"C:\Users",
                r"C:\Program Files",
                r"C:\ProgramData",
                r"D:\Keep\file.txt",
                r"D:\System Volume Information\x",
                r"\\server\share\x",
                r"relative\x",
                r"C:\Temp\..\Windows\System32\a",
                r"C:x",
            ] {
                assert!(blocked(p, policy), "{p} must be blocked for {policy:?}");
            }
        }
    }

    #[test]
    fn parent_of_protected_folder_is_blocked() {
        let g = Guard::new(&[PathBuf::from(r"D:\work\secret")]);
        assert!(g.check(Path::new(r"D:\work"), Policy::UserPicked).is_err());
        assert!(g.check(Path::new(r"D:\work\other"), Policy::UserPicked).is_ok());
        // A name that merely starts the same is another folder.
        assert!(g.check(Path::new(r"D:\work\secret2"), Policy::UserPicked).is_ok());
    }

    #[test]
    fn rules_reach_caches_but_not_personal_folders() {
        assert!(!blocked(r"C:\Windows\Temp\a.tmp", Policy::Rule));
        let profile = env_path("USERPROFILE").unwrap();
        let g = guard();
        assert!(g.check(&profile.join(r"AppData\Local\Temp\a.tmp"), Policy::Rule).is_ok());
        assert!(g.check(&profile.join(r"Documents\a.txt"), Policy::Rule).is_err());
        assert!(g.check(&profile.join(r"Downloads\a.txt"), Policy::Rule).is_err());
        assert!(g.check(&profile.join(r"Downloads\a.txt"), Policy::UserPicked).is_ok());
        assert!(g.check(&profile.join("NTUSER.DAT"), Policy::UserPicked).is_err());
    }

    #[test]
    fn leftovers_only_directly_under_program_folders() {
        assert!(!blocked(r"C:\Program Files\SomeOldApp", Policy::Leftover));
        assert!(blocked(r"C:\Program Files\Common Files", Policy::Leftover));
        assert!(blocked(r"C:\ProgramData\Microsoft", Policy::Leftover));
        assert!(blocked(r"D:\Games\SomeOldApp", Policy::Leftover));
        assert!(blocked(r"C:\Program Files\A\B\C", Policy::Leftover));
    }

    #[test]
    fn junction_in_a_parent_does_not_hide_the_target() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("f"), "x").unwrap();
        let link = tmp.path().join("link");
        let ok = std::process::Command::new(crate::util::system32("cmd.exe"))
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&real)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok);
        assert!(is_link_or_cloud(&std::fs::symlink_metadata(&link).unwrap()));
        let g = Guard::new(&[strip_verbatim(&std::fs::canonicalize(&real).unwrap())]);
        assert!(g.check(&link.join("f"), Policy::UserPicked).is_err());
    }
}
