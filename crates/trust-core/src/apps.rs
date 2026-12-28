//! Installed programs and their own uninstallers.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;
use winreg::RegKey;
use winreg::enums::*;

use crate::registry::{Hive, read};
use crate::util::{is_elevated, system32, wide};
use crate::{Ctx, Error, Result};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct App {
    /// `hkcu|key`, `hklm|key`, `hklm32|key` or `store|package full name`.
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub size: u64,
    /// `yyyymmdd` as the installer wrote it.
    pub installed: String,
    pub location: Option<PathBuf>,
    pub store: bool,
    pub machine: bool,
}

fn branch(id: &str) -> Result<(Hive, String)> {
    let (scope, key) = id.split_once('|').ok_or_else(|| Error::Invalid(id.into()))?;
    if key.is_empty() || key.contains(['\\', '/']) {
        return Err(Error::Invalid(id.into()));
    }
    Ok(match scope {
        "hkcu" => (Hive::Hkcu, format!(r"{UNINSTALL}\{key}")),
        "hklm" => (Hive::Hklm, format!(r"{UNINSTALL}\{key}")),
        "hklm32" => (Hive::Hklm, format!(r"{UNINSTALL32}\{key}")),
        _ => return Err(Error::Invalid(id.into())),
    })
}

fn classic(scope: &str, hive: Hive, base: &str, out: &mut Vec<App>) {
    let flags = KEY_READ | KEY_WOW64_64KEY;
    let Ok(root) = hive.key().open_subkey_with_flags(base, flags) else { return };
    for key in root.enum_keys().flatten() {
        let Ok(k) = root.open_subkey_with_flags(&key, flags) else { continue };
        let text = |n: &str| k.get_value::<String, _>(n).unwrap_or_default().trim().to_string();
        let number = |n: &str| k.get_value::<u32, _>(n).unwrap_or(0);
        let name = text("DisplayName");
        // The same filter Windows Settings uses: components, patches and parts of other programs.
        if name.is_empty()
            || number("SystemComponent") == 1
            || !text("ParentKeyName").is_empty()
            || !text("ReleaseType").is_empty()
            || (text("UninstallString").is_empty() && number("WindowsInstaller") == 0)
        {
            continue;
        }
        let location = Some(PathBuf::from(text("InstallLocation").trim_matches('"'))).filter(|p| p.is_absolute());
        out.push(App {
            id: format!("{scope}|{key}"),
            name,
            publisher: text("Publisher"),
            version: text("DisplayVersion"),
            size: u64::from(number("EstimatedSize")) * 1024,
            installed: text("InstallDate"),
            location,
            store: false,
            machine: hive == Hive::Hklm,
        });
    }
}

fn store(out: &mut Vec<App>) -> Result<()> {
    use windows::ApplicationModel::PackageSignatureKind;
    use windows::Management::Deployment::PackageManager;
    use windows::core::HSTRING;
    // An empty SID means the current user, which needs no administrator rights.
    for p in PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())? {
        let get = || -> windows::core::Result<Option<App>> {
            if p.IsFramework()? || p.IsResourcePackage()? || p.SignatureKind()? == PackageSignatureKind::System {
                return Ok(None);
            }
            let id = p.Id()?;
            let v = id.Version()?;
            let name = p.DisplayName().map(|n| n.to_string()).unwrap_or_default();
            if name.is_empty() || name.starts_with("ms-resource:") {
                return Ok(None);
            }
            Ok(Some(App {
                id: format!("store|{}", id.FullName()?),
                name,
                publisher: p.PublisherDisplayName().map(|n| n.to_string()).unwrap_or_default(),
                version: format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision),
                size: 0,
                installed: String::new(),
                location: p.InstalledPath().ok().map(|s| PathBuf::from(s.to_string())),
                store: true,
                machine: false,
            }))
        };
        if let Ok(Some(a)) = get() {
            out.push(a);
        }
    }
    Ok(())
}

pub fn list() -> Vec<App> {
    let mut out = vec![];
    classic("hkcu", Hive::Hkcu, UNINSTALL, &mut out);
    classic("hklm", Hive::Hklm, UNINSTALL, &mut out);
    classic("hklm32", Hive::Hklm, UNINSTALL32, &mut out);
    let _ = store(&mut out);
    out.sort_by_key(|a| a.name.to_lowercase());
    // The same entry can show up in both registry views.
    out.dedup_by(|a, b| a.name == b.name && a.version == b.version && a.publisher == b.publisher && a.store == b.store);
    out
}

/// `DisplayIcon` as the installer wrote it.
pub(crate) fn display_icon(id: &str) -> Option<String> {
    let (hive, path) = branch(id).ok()?;
    hive.key().open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY).ok()?.get_value("DisplayIcon").ok()
}

pub fn is_installed(id: &str) -> bool {
    if id.starts_with("store|") {
        return list().iter().any(|a| a.id == id);
    }
    branch(id).is_ok_and(|(h, p)| h.key().open_subkey_with_flags(p, KEY_READ | KEY_WOW64_64KEY).is_ok())
}

/// Program and arguments from an uninstall command. MSI entries become a real `/X` call,
/// because many of them are registered as "modify" (`/I`).
pub fn parse_uninstall(command: &str) -> Result<(PathBuf, String)> {
    let lower = command.to_lowercase();
    if lower.contains("msiexec") {
        let guid = command
            .find('{')
            .and_then(|a| command[a..].find('}').map(|b| &command[a..=a + b]))
            .filter(|g| g.len() == 38 && g[1..37].chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
            .ok_or_else(|| Error::Invalid(command.into()))?;
        return Ok((system32("msiexec.exe"), format!("/X{guid}")));
    }
    let exe = crate::startup::exe_of(command).filter(|e| e.is_absolute()).ok_or_else(|| Error::Invalid(command.into()))?;
    let full = crate::util::expand_env(command.trim())?;
    let rest = full.trim_start_matches('"');
    let args = rest.get(exe.as_os_str().len()..).unwrap_or("").trim_start_matches('"').trim().to_string();
    Ok((exe, args))
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Removed,
    /// The user cancelled inside the uninstaller, the program is still there.
    Kept,
    /// The uninstaller removed its entry, but every program file is still in this folder.
    Untouched(PathBuf),
}

/// The folder of the program. Bundles (WiX Burn) give no folder themselves: then it is the
/// one of their hidden part with the same name and version.
fn home(hive: Hive, path: &str) -> Option<PathBuf> {
    let flags = KEY_READ | KEY_WOW64_64KEY;
    let text = |k: &RegKey, n: &str| k.get_value::<String, _>(n).unwrap_or_default().trim().to_string();
    let folder = |k: &RegKey| {
        Some(PathBuf::from(text(k, "InstallLocation").trim_matches('"'))).filter(|p| p.is_absolute() && p.is_dir())
    };
    let entry = hive.key().open_subkey_with_flags(path, flags).ok()?;
    if let Some(f) = folder(&entry) {
        return Some(f);
    }
    let (name, version) = (crate::leftovers::simplify(&text(&entry, "DisplayName"))?, text(&entry, "DisplayVersion"));
    [(Hive::Hkcu, UNINSTALL), (Hive::Hklm, UNINSTALL), (Hive::Hklm, UNINSTALL32)].into_iter().find_map(|(hive, base)| {
        let root = hive.key().open_subkey_with_flags(base, flags).ok()?;
        root.enum_keys().flatten().find_map(|key| {
            let k = root.open_subkey_with_flags(key, flags).ok()?;
            let part = k.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1
                && text(&k, "DisplayVersion") == version
                && crate::leftovers::simplify(&text(&k, "DisplayName")).as_ref() == Some(&name);
            if part { folder(&k) } else { None }
        })
    })
}

/// Programs in a folder and one level below, without uninstallers: those often delete themselves later.
fn programs_in(dir: &Path) -> Vec<PathBuf> {
    let read = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().collect::<Vec<_>>();
    let mut entries = read(dir);
    for e in read(dir) {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            entries.extend(read(&e.path()));
        }
    }
    entries
        .iter()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            name.ends_with(".exe") && !name.starts_with("unin")
        })
        .map(|e| e.path())
        .collect()
}

/// One missing program is enough to know that the uninstaller did its work.
fn untouched(programs: &[PathBuf]) -> bool {
    !programs.is_empty() && programs.iter().all(|p| p.exists())
}

/// Runs the program's own uninstaller and waits until its entry is gone or the window is closed.
/// A missing entry alone proves nothing: some uninstallers drop it although removing the files failed.
pub fn uninstall(id: &str, ctx: &Ctx) -> Result<Outcome> {
    if let Some(full_name) = id.strip_prefix("store|") {
        use windows::Management::Deployment::PackageManager;
        if !list().iter().any(|a| a.id == id) {
            return Err(Error::NotFound(id.into()));
        }
        let r = PackageManager::new()?.RemovePackageAsync(&full_name.into())?.join()?;
        let text = r.ErrorText()?.to_string();
        return if text.is_empty() { Ok(Outcome::Removed) } else { Err(Error::Windows(text)) };
    }
    let (hive, path) = branch(id)?;
    // Any program running as the user can edit HKCU, so its command must never run elevated.
    if hive == Hive::Hkcu && is_elevated() {
        return Err(Error::Blocked("per-user program from an elevated process".into()));
    }
    let key: RegKey = hive
        .key()
        .open_subkey_with_flags(&path, KEY_READ | KEY_WOW64_64KEY)
        .map_err(|_| Error::NotFound(id.into()))?;
    let command: String = key.get_value("UninstallString")?;
    drop(key);
    let (exe, args) = parse_uninstall(&command)?;
    if !exe.exists() {
        return Err(Error::NotFound(exe.display().to_string()));
    }
    let folder = home(hive, &path);
    let programs = folder.as_deref().map(programs_in).unwrap_or_default();
    shell_run_and_wait(&exe, &args, ctx)?;
    // Inno and NSIS copy themselves to %TEMP% and return at once: give the entry time to go.
    let present = || read(hive, &path, "UninstallString").ok().flatten().is_some();
    let mut quiet = 0;
    while present() && quiet < 6 {
        ctx.check()?;
        std::thread::sleep(Duration::from_millis(500));
        quiet = if uninstaller_running() { 0 } else { quiet + 1 };
    }
    if present() {
        return Ok(Outcome::Kept);
    }
    // Some delete their files only after their entry.
    quiet = 0;
    while untouched(&programs) && quiet < 10 {
        ctx.check()?;
        std::thread::sleep(Duration::from_millis(500));
        quiet = if uninstaller_running() { 0 } else { quiet + 1 };
    }
    Ok(match folder {
        Some(f) if untouched(&programs) => Outcome::Untouched(f),
        _ => Outcome::Removed,
    })
}

/// Temporary copies used by the common installers (`_iu14D2N.tmp`, `Un_A.exe`, `Au_.exe`).
fn uninstaller_running() -> bool {
    crate::cleaner::running_processes().iter().any(|n| {
        n.starts_with("_iu") || n.starts_with("un_") || n.starts_with("au_") || n.starts_with("unins")
    })
}

/// ShellExecute, so an uninstaller that needs administrator rights can ask for them itself.
fn shell_run_and_wait(exe: &Path, args: &str, ctx: &Ctx) -> Result<()> {
    use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::WaitForSingleObject;
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::PCWSTR;
    let (file, params) = (wide(exe), wide(args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info)?;
        if info.hProcess.is_invalid() {
            return Ok(());
        }
        // Cancelling only stops waiting. Killing an uninstaller half way would leave a broken program.
        while WaitForSingleObject(info.hProcess, 300) != WAIT_OBJECT_0 && !ctx.cancelled() {}
        let _ = CloseHandle(info.hProcess);
    }
    ctx.check()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_commands() {
        let (exe, args) = parse_uninstall("MsiExec.exe /I{23170F69-40C1-2702-2301-000001000000}").unwrap();
        assert!(exe.ends_with("msiexec.exe"));
        assert_eq!(args, "/X{23170F69-40C1-2702-2301-000001000000}");
        assert!(parse_uninstall("msiexec /X{evil} & calc").is_err());
        let (exe, args) = parse_uninstall(r#""C:\Program Files\A\unins000.exe" /LOG"#).unwrap();
        assert_eq!((exe, args.as_str()), (r"C:\Program Files\A\unins000.exe".into(), "/LOG"));
        let (exe, args) = parse_uninstall(r"C:\Program Files\A\uninstall.exe").unwrap();
        assert_eq!((exe, args.as_str()), (r"C:\Program Files\A\uninstall.exe".into(), ""));
        assert!(parse_uninstall("cmd /c del").is_err());
    }

    #[test]
    fn ids_cannot_escape_the_uninstall_key() {
        assert!(branch(r"hklm|..\Run").is_err());
        assert!(branch("hklm|").is_err());
        assert!(branch("other|x").is_err());
    }

    #[test]
    fn untouched_only_while_every_program_is_there() {
        let tmp = tempfile::tempdir().unwrap();
        let at = |n: &str| tmp.path().join(n);
        std::fs::create_dir_all(at("bin/deep")).unwrap();
        for f in ["App.exe", "bin/tool.EXE", "unins000.exe", "readme.txt", "bin/deep/far.exe"] {
            std::fs::write(at(f), "").unwrap();
        }
        let mut found = programs_in(tmp.path());
        found.sort();
        assert_eq!(found.iter().map(|p| p.file_name().unwrap().to_str().unwrap()).collect::<Vec<_>>(), ["App.exe", "tool.EXE"]);
        assert!(untouched(&found));
        std::fs::remove_file(at("App.exe")).unwrap();
        assert!(!untouched(&found));
        assert!(!untouched(&[]));
    }

    /// Like PowerToys: the visible entry has no folder, its hidden part does.
    #[test]
    fn a_bundle_gets_the_folder_of_its_hidden_part() {
        let tmp = tempfile::tempdir().unwrap();
        let name = format!("TRustBundleTest{}", std::process::id());
        let key = |n: &str| format!(r"{UNINSTALL}\{name}{n}");
        let make = |n: &str, version: &str, folder: &str| {
            let (k, _) = Hive::Hkcu.key().create_subkey(key(n)).unwrap();
            k.set_value("DisplayName", &format!("{name} x64")).unwrap();
            k.set_value("DisplayVersion", &version).unwrap();
            if !folder.is_empty() {
                k.set_value("SystemComponent", &1u32).unwrap();
                k.set_value("InstallLocation", &folder).unwrap();
            }
        };
        make("a", "1.0", "");
        make("b", "2.0", &tmp.path().display().to_string());
        let other_version = home(Hive::Hkcu, &key("a"));
        make("b", "1.0", &tmp.path().display().to_string());
        let same_version = home(Hive::Hkcu, &key("a"));
        for n in ["a", "b"] {
            Hive::Hkcu.key().delete_subkey_all(key(n)).unwrap();
        }
        assert_eq!(other_version, None);
        assert_eq!(same_version.as_deref(), Some(tmp.path()));
    }

    #[test]
    fn lists_real_programs() {
        let l = list();
        assert!(l.iter().any(|a| !a.store));
        assert!(l.iter().all(|a| !a.name.is_empty()));
    }
}
