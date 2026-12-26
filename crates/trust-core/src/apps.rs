//! Installed programs and their own uninstallers.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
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

/// Runs the program's own uninstaller and waits until its entry is gone or the window is closed.
/// `Ok(false)`: the user cancelled inside the uninstaller, the program is still there.
pub fn uninstall(id: &str, ctx: &Ctx) -> Result<bool> {
    if let Some(full_name) = id.strip_prefix("store|") {
        use windows::Management::Deployment::PackageManager;
        if !list().iter().any(|a| a.id == id) {
            return Err(Error::NotFound(id.into()));
        }
        let r = PackageManager::new()?.RemovePackageAsync(&full_name.into())?.join()?;
        let text = r.ErrorText()?.to_string();
        return if text.is_empty() { Ok(true) } else { Err(Error::Windows(text)) };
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
    shell_run_and_wait(&exe, &args, ctx)?;
    // Inno and NSIS copy themselves to %TEMP% and return at once: give the entry time to go.
    let present = || read(hive, &path, "UninstallString").ok().flatten().is_some();
    let mut quiet = 0;
    while present() && quiet < 6 {
        ctx.check()?;
        std::thread::sleep(Duration::from_millis(500));
        quiet = if uninstaller_running() { 0 } else { quiet + 1 };
    }
    Ok(!present())
}

/// Temporary copies used by the common installers (`_iu14D2N.tmp`, `Un_A.exe`, `Au_.exe`).
fn uninstaller_running() -> bool {
    crate::cleaner::running_processes().iter().any(|n| {
        n.starts_with("_iu") || n.starts_with("un_") || n.starts_with("au_") || n.starts_with("unins")
    })
}

/// ShellExecute, so an uninstaller that needs administrator rights can ask for them itself.
fn shell_run_and_wait(exe: &std::path::Path, args: &str, ctx: &Ctx) -> Result<()> {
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
    fn lists_real_programs() {
        let l = list();
        assert!(l.iter().any(|a| !a.store));
        assert!(l.iter().all(|a| !a.name.is_empty()));
    }
}
