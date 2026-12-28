//! Startup apps. Enabling and disabling uses `StartupApproved`, exactly like Task Manager:
//! the program's own entry is never deleted.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use winreg::enums::*;

use crate::registry::{self, Hive, Raw, Snapshot};
use crate::util::{env_path, expand_env};
use crate::{Error, Result};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const PACKAGED: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    UserRun,
    MachineRun,
    MachineRun32,
    UserFolder,
    MachineFolder,
    StoreApp,
}

impl Source {
    const ALL: [Source; 6] = [
        Source::UserRun,
        Source::MachineRun,
        Source::MachineRun32,
        Source::UserFolder,
        Source::MachineFolder,
        Source::StoreApp,
    ];
    fn tag(self) -> &'static str {
        match self {
            Source::UserRun => "user_run",
            Source::MachineRun => "machine_run",
            Source::MachineRun32 => "machine_run32",
            Source::UserFolder => "user_folder",
            Source::MachineFolder => "machine_folder",
            Source::StoreApp => "store_app",
        }
    }
    fn hive(self) -> Hive {
        match self {
            Source::UserRun | Source::UserFolder | Source::StoreApp => Hive::Hkcu,
            _ => Hive::Hklm,
        }
    }
    fn approved(self) -> String {
        let leaf = match self {
            Source::UserRun | Source::MachineRun => "Run",
            Source::MachineRun32 => "Run32",
            _ => "StartupFolder",
        };
        format!(r"{APPROVED}\{leaf}")
    }
    fn folder(self) -> Option<PathBuf> {
        let base = match self {
            Source::UserFolder => env_path("APPDATA")?,
            Source::MachineFolder => env_path("ProgramData")?,
            _ => return None,
        };
        Some(base.join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StartupItem {
    /// `source|name`
    pub id: String,
    pub name: String,
    pub source: Source,
    pub command: String,
    pub exe: Option<PathBuf>,
    /// The program behind the entry no longer exists.
    pub missing: bool,
    pub enabled: bool,
    pub admin: bool,
}

/// First byte: even = enabled, odd = disabled. No value = enabled.
fn approved_enabled(raw: Option<&Raw>) -> bool {
    raw.and_then(|r| r.bytes.first()).is_none_or(|b| b & 1 == 0)
}

fn approved_value(enabled: bool) -> Raw {
    let mut bytes = vec![if enabled { 2 } else { 3 }, 0, 0, 0];
    let time = if enabled { 0 } else { (crate::util::now_ms() + 11_644_473_600_000) * 10_000 };
    bytes.extend(time.to_le_bytes());
    Raw { kind: 3, bytes }
}

/// The program in a command line: quoted, or the shortest prefix that is a file.
pub fn exe_of(command: &str) -> Option<PathBuf> {
    let full = expand_env(command.trim()).ok()?;
    if let Some(rest) = full.strip_prefix('"') {
        return rest.split('"').next().filter(|s| !s.is_empty()).map(PathBuf::from);
    }
    let mut end = 0;
    for word in full.split_inclusive(' ') {
        end += word.len();
        let p = Path::new(full[..end].trim_end());
        if p.is_file() {
            return Some(p.into());
        }
        if p.extension().is_none() && p.with_extension("exe").is_file() {
            return Some(p.with_extension("exe"));
        }
    }
    // Not found: up to ".exe" is still the best name for a missing program.
    let lower = full.to_lowercase();
    lower.find(".exe").filter(|&i| full.is_char_boundary(i + 4)).map(|i| PathBuf::from(&full[..i + 4]))
}

fn run_items(source: Source, out: &mut Vec<StartupItem>) {
    let path = if source == Source::MachineRun32 { RUN32 } else { RUN };
    let Ok(key) = source.hive().key().open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY) else { return };
    for (name, value) in key.enum_values().flatten() {
        let command = winreg::types::FromRegValue::from_reg_value(&value).unwrap_or_else(|_: std::io::Error| String::new());
        if name.is_empty() || command.is_empty() {
            continue;
        }
        let exe = exe_of(&command);
        let approved = registry::read(source.hive(), &source.approved(), &name).ok().flatten();
        out.push(StartupItem {
            id: format!("{}|{name}", source.tag()),
            // A bare name such as "rundll32.exe" is found through PATH, so it is not "missing".
            missing: exe.as_ref().is_some_and(|e| e.is_absolute() && !e.exists()),
            name,
            source,
            command,
            exe,
            enabled: approved_enabled(approved.as_ref()),
            admin: source.hive() == Hive::Hklm,
        });
    }
}

fn folder_items(source: Source, out: &mut Vec<StartupItem>) {
    let Some(Ok(files)) = source.folder().map(std::fs::read_dir) else { return };
    for f in files.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let approved = registry::read(source.hive(), &source.approved(), &name).ok().flatten();
        let target = shortcut_target(&f.path());
        out.push(StartupItem {
            id: format!("{}|{name}", source.tag()),
            name: f.path().file_stem().map_or(name.clone(), |s| s.to_string_lossy().into_owned()),
            source,
            command: target.as_ref().unwrap_or(&f.path()).display().to_string(),
            missing: target.as_ref().is_some_and(|t| !t.exists()),
            exe: target.or(Some(f.path())),
            enabled: approved_enabled(approved.as_ref()),
            admin: source.hive() == Hive::Hklm,
        });
    }
}

fn store_items(out: &mut Vec<StartupItem>) {
    let flags = KEY_READ | KEY_WOW64_64KEY;
    let Ok(root) = Hive::Hkcu.key().open_subkey_with_flags(PACKAGED, flags) else { return };
    for family in root.enum_keys().flatten() {
        let Ok(pkg) = root.open_subkey_with_flags(&family, flags) else { continue };
        for task in pkg.enum_keys().flatten() {
            // 0 disabled, 1 disabled by the user, 2 enabled. 3 and 4 are set by policy.
            let state = registry::read_dword(Hive::Hkcu, &format!(r"{PACKAGED}\{family}\{task}"), "State");
            let Some(state @ 0..=2) = state else { continue };
            let short = family.split('_').next().unwrap_or(&family);
            out.push(StartupItem {
                id: format!("{}|{family}\\{task}", Source::StoreApp.tag()),
                name: short.rsplit('.').next().unwrap_or(short).to_string(),
                source: Source::StoreApp,
                command: format!("{family}!{task}"),
                exe: None,
                missing: false,
                enabled: state == 2,
                admin: false,
            });
        }
    }
}

pub fn list() -> Vec<StartupItem> {
    let mut out = vec![];
    for s in Source::ALL {
        match s {
            Source::StoreApp => store_items(&mut out),
            Source::UserFolder | Source::MachineFolder => folder_items(s, &mut out),
            _ => run_items(s, &mut out),
        }
    }
    out.sort_by_key(|i| i.name.to_lowercase());
    out
}

pub fn find(id: &str) -> Result<StartupItem> {
    list().into_iter().find(|i| i.id == id).ok_or_else(|| Error::NotFound(id.into()))
}

/// Only works on an entry that exists right now, so an id can never name some other value.
pub fn set_enabled(id: &str, enabled: bool) -> Result<()> {
    let item = find(id)?;
    let name = id.split_once('|').map(|(_, n)| n).unwrap_or_default();
    let snapshot = if item.source == Source::StoreApp {
        Snapshot {
            hive: Hive::Hkcu,
            path: format!(r"{PACKAGED}\{name}"),
            name: "State".into(),
            value: Some(Raw::dword(if enabled { 2 } else { 1 })),
        }
    } else {
        Snapshot {
            hive: item.source.hive(),
            path: item.source.approved(),
            name: name.into(),
            value: Some(approved_value(enabled)),
        }
    };
    registry::write(&snapshot)
}

/// Target of a `.lnk` file.
pub fn shortcut_target(path: &Path) -> Option<PathBuf> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{Interface, PCWSTR};
    if !path.extension()?.eq_ignore_ascii_case("lnk") {
        return None;
    }
    crate::util::com();
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let read = || -> windows::core::Result<String> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?.Load(PCWSTR(crate::util::wide(path).as_ptr()), STGM_READ)?;
            let mut buf = [0u16; 1024];
            link.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
            Ok(crate::util::from_wide(&buf))
        };
        let r = read();
        if init.is_ok() {
            CoUninitialize();
        }
        r.ok().filter(|s| !s.is_empty()).map(PathBuf::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_flag_round_trip() {
        assert!(approved_enabled(None));
        assert!(approved_enabled(Some(&approved_value(true))));
        assert!(!approved_enabled(Some(&approved_value(false))));
        assert_eq!(approved_value(false).bytes.len(), 12);
        // Written by Windows itself in some versions.
        assert!(approved_enabled(Some(&Raw { kind: 3, bytes: vec![6, 0, 0, 0] })));
    }

    #[test]
    fn exe_from_command_lines() {
        assert_eq!(exe_of(r#""C:\A B\x.exe" --hidden"#), Some(r"C:\A B\x.exe".into()));
        let np = crate::util::system32("notepad.exe");
        assert_eq!(exe_of(&format!("{} /p file", np.display())), Some(np));
        assert_eq!(exe_of(r"C:\Gone App\y.exe -s"), Some(r"C:\Gone App\y.exe".into()));
        assert_eq!(exe_of(""), None);
    }

    #[test]
    fn disable_and_enable_a_real_run_entry() {
        let name = format!("TRustTest{}", std::process::id());
        let run = Snapshot {
            hive: Hive::Hkcu,
            path: RUN.into(),
            name: name.clone(),
            value: Some(Raw::string(r"C:\nope\x.exe")),
        };
        registry::write(&run).unwrap();
        let id = format!("user_run|{name}");
        let first = find(&id).unwrap();
        set_enabled(&id, false).unwrap();
        let second = find(&id).unwrap();
        set_enabled(&id, true).unwrap();
        let third = find(&id).unwrap();
        registry::write(&Snapshot { value: None, ..run }).unwrap();
        registry::write(&Snapshot { hive: Hive::Hkcu, path: Source::UserRun.approved(), name, value: None }).unwrap();
        assert!(first.enabled && first.missing && !second.enabled && third.enabled);
        assert!(set_enabled(&id, false).is_err());
    }
}
