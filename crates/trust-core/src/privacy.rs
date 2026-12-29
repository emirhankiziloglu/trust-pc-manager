//! Privacy switches and Windows preferences. Every one can be put back to exactly the value it had.
//! Nothing here touches Defender, SmartScreen, the firewall, UAC or Windows Update.

use serde::{Deserialize, Serialize};

use crate::cmd::{self, Encoding};
use crate::registry::{self, Hive, Raw, Snapshot};
use crate::services::{self, StartType};
use crate::util::system32;
use crate::{Error, Result};
use Hive::*;

#[derive(Debug, Clone, Copy)]
enum Val {
    N(u32),
    S(&'static str),
    /// A number kept as text that counts as set when this bit is missing, and the text to write.
    Without(u32, &'static str),
}

impl Val {
    fn raw(self) -> Raw {
        match self {
            Val::N(v) => Raw::dword(v),
            Val::S(v) | Val::Without(_, v) => Raw::string(v),
        }
    }
    fn is(self, found: &Raw) -> bool {
        match self {
            Val::N(v) => found.as_dword() == Some(v),
            Val::S(v) => text(found).as_deref() == Some(v),
            Val::Without(bit, _) => text(found).and_then(|t| t.trim().parse::<u32>().ok()).is_some_and(|n| n & bit == 0),
        }
    }
}

/// Without the closing zeros: not every program writes them.
fn text(raw: &Raw) -> Option<String> {
    let units: Vec<u16> = raw.bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    (raw.kind == 1).then(|| String::from_utf16_lossy(&units).trim_end_matches('\0').into())
}

#[derive(Debug, Clone, Copy)]
enum Action {
    Dword(Hive, &'static str, &'static str, u32),
    /// Value when on, value Windows ships with.
    Choice(Hive, &'static str, &'static str, Val, Val),
    Service(&'static str),
    Task(&'static str),
}

#[derive(Debug, Clone, Copy)]
pub struct Tweak {
    pub id: &'static str,
    pub group: &'static str,
    /// Part of the recommended set: no feature is lost.
    pub recommended: bool,
    actions: &'static [Action],
}

impl Tweak {
    pub fn admin(&self) -> bool {
        self.actions.iter().any(|a| !matches!(a, Action::Dword(Hkcu, ..) | Action::Choice(Hkcu, ..)))
    }
}

const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const SYS: &str = r"SOFTWARE\Policies\Microsoft\Windows\System";

const EDGE: &str = r"SOFTWARE\Policies\Microsoft\Edge";
const THEME: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const MOUSE: &str = r"Control Panel\Mouse";
const STICKY: &str = r"Control Panel\Accessibility\StickyKeys";

macro_rules! tweak {
    ($id:literal, $group:literal, $rec:literal, $($a:expr),+ $(,)?) => {
        Tweak { id: $id, group: $group, recommended: $rec, actions: &[$($a),+] }
    };
}
use Action::{Choice as C, Dword as D, Service as S, Task as T};
use Val::N;

/// Texts live in the UI under `tweak.<id>`.
pub const TWEAKS: &[Tweak] = &[
    tweak!("advertising_id", "ads", true, D(Hkcu, r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", 0)),
    tweak!("tailored_experiences", "ads", true, D(Hkcu, r"Software\Microsoft\Windows\CurrentVersion\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", 0)),
    tweak!("suggested_apps", "ads", true,
        D(Hkcu, CDM, "SilentInstalledAppsEnabled", 0),
        D(Hkcu, CDM, "SystemPaneSuggestionsEnabled", 0),
        D(Hkcu, CDM, "SubscribedContent-338388Enabled", 0),
    ),
    tweak!("settings_suggestions", "ads", true,
        D(Hkcu, CDM, "SubscribedContent-338393Enabled", 0),
        D(Hkcu, CDM, "SubscribedContent-353694Enabled", 0),
        D(Hkcu, CDM, "SubscribedContent-353696Enabled", 0),
    ),
    tweak!("tips", "ads", true,
        D(Hkcu, CDM, "SubscribedContent-338389Enabled", 0),
        D(Hkcu, CDM, "SoftLandingEnabled", 0),
        D(Hkcu, r"Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement", "ScoobeSystemSettingEnabled", 0),
    ),
    tweak!("start_recommendations", "ads", true, D(Hkcu, ADV, "Start_IrisRecommendations", 0)),
    tweak!("explorer_ads", "ads", true, D(Hkcu, ADV, "ShowSyncProviderNotifications", 0)),
    tweak!("feedback", "telemetry", true, D(Hkcu, r"Software\Microsoft\Siuf\Rules", "NumberOfSIUFInPeriod", 0)),
    tweak!("typing_data", "telemetry", true, D(Hkcu, r"Software\Microsoft\Input\TIPC", "Enabled", 0)),
    tweak!("telemetry_level", "telemetry", true, D(Hklm, r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", "AllowTelemetry", 1)),
    tweak!("telemetry_service", "telemetry", false, S("DiagTrack")),
    tweak!("telemetry_tasks", "telemetry", true,
        T(r"\Microsoft\Windows\Customer Experience Improvement Program\Consolidator"),
        T(r"\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip"),
    ),
    tweak!("activity_history", "activity", true,
        D(Hklm, SYS, "PublishUserActivities", 0),
        D(Hklm, SYS, "UploadUserActivities", 0),
    ),
    tweak!("app_launch_tracking", "activity", false, D(Hkcu, ADV, "Start_TrackProgs", 0)),
    tweak!("inking_personalization", "activity", false,
        D(Hkcu, r"Software\Microsoft\InputPersonalization", "RestrictImplicitInkCollection", 1),
        D(Hkcu, r"Software\Microsoft\InputPersonalization", "RestrictImplicitTextCollection", 1),
        D(Hkcu, r"Software\Microsoft\InputPersonalization\TrainedDataStore", "HarvestContacts", 0),
    ),
    tweak!("web_search", "search", false, D(Hkcu, r"Software\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions", 1)),
    tweak!("search_highlights", "search", false, D(Hkcu, r"Software\Microsoft\Windows\CurrentVersion\SearchSettings", "IsDynamicSearchBoxEnabled", 0)),
    tweak!("cloud_search", "search", false,
        D(Hkcu, r"Software\Microsoft\Windows\CurrentVersion\SearchSettings", "IsMSACloudSearchEnabled", 0),
        D(Hkcu, r"Software\Microsoft\Windows\CurrentVersion\SearchSettings", "IsAADCloudSearchEnabled", 0),
    ),
    tweak!("language_list", "activity", false, D(Hkcu, r"Control Panel\International\User Profile", "HttpAcceptLanguageOptOut", 1)),
    tweak!("recall", "activity", false,
        D(Hklm, r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI", "DisableAIDataAnalysis", 1),
        D(Hklm, r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI", "AllowRecallEnablement", 0),
    ),
    tweak!("delivery_optimization", "telemetry", false, D(Hklm, r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode", 0)),
    tweak!("edge_extras", "ads", false,
        D(Hklm, EDGE, "PersonalizationReportingEnabled", 0),
        D(Hklm, EDGE, "ShowRecommendationsEnabled", 0),
        D(Hklm, EDGE, "EdgeShoppingAssistantEnabled", 0),
        D(Hklm, EDGE, "ShowMicrosoftRewards", 0),
        D(Hklm, EDGE, "DefaultBrowserSettingsCampaignEnabled", 0),
    ),
];

/// How Windows looks and behaves. Never part of a scan or its score: this is taste, not a fault.
pub const PREFERENCES: &[Tweak] = &[
    tweak!("show_extensions", "explorer", false, C(Hkcu, ADV, "HideFileExt", N(0), N(1))),
    tweak!("show_hidden", "explorer", false, C(Hkcu, ADV, "Hidden", N(1), N(2))),
    tweak!("open_this_pc", "explorer", false, C(Hkcu, ADV, "LaunchTo", N(1), N(2))),
    tweak!("taskbar_left", "taskbar", false, C(Hkcu, ADV, "TaskbarAl", N(0), N(1))),
    tweak!("end_task", "taskbar", false, C(Hkcu, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings", "TaskbarEndTask", N(1), N(0))),
    tweak!("no_task_view", "taskbar", false, C(Hkcu, ADV, "ShowTaskViewButton", N(0), N(1))),
    tweak!("no_widgets", "taskbar", false, D(Hklm, r"SOFTWARE\Policies\Microsoft\Dsh", "AllowNewsAndInterests", 0)),
    tweak!("dark_mode", "input", false,
        C(Hkcu, THEME, "AppsUseLightTheme", N(0), N(1)),
        C(Hkcu, THEME, "SystemUsesLightTheme", N(0), N(1)),
    ),
    tweak!("scrollbars", "input", false, C(Hkcu, r"Control Panel\Accessibility", "DynamicScrollbars", N(0), N(1))),
    tweak!("no_mouse_acceleration", "input", false,
        C(Hkcu, MOUSE, "MouseSpeed", Val::S("0"), Val::S("1")),
        C(Hkcu, MOUSE, "MouseThreshold1", Val::S("0"), Val::S("6")),
        C(Hkcu, MOUSE, "MouseThreshold2", Val::S("0"), Val::S("10")),
    ),
    tweak!("no_sticky_keys", "input", false, C(Hkcu, STICKY, "Flags", Val::Without(4, "506"), Val::S("510"))),
    tweak!("long_paths", "system", false, C(Hklm, r"SYSTEM\CurrentControlSet\Control\FileSystem", "LongPathsEnabled", N(1), N(0))),
    tweak!("detailed_crash", "system", false, C(Hklm, r"SYSTEM\CurrentControlSet\Control\CrashControl", "DisplayParameters", N(1), N(0))),
    tweak!("verbose_logon", "system", false, D(Hklm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System", "VerboseStatus", 1)),
];

fn all() -> impl Iterator<Item = &'static Tweak> {
    TWEAKS.iter().chain(PREFERENCES)
}

pub fn is_preference(id: &str) -> bool {
    PREFERENCES.iter().any(|t| t.id == id)
}

/// What a tweak replaced.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Before {
    pub values: Vec<Snapshot>,
    pub services: Vec<(String, StartType)>,
    pub tasks: Vec<(String, bool)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweakState {
    pub id: String,
    pub group: String,
    pub recommended: bool,
    pub admin: bool,
    pub applied: bool,
    /// Not on this Windows edition.
    pub available: bool,
}

pub fn find(id: &str) -> Result<&'static Tweak> {
    all().find(|t| t.id == id).ok_or_else(|| Error::NotFound(id.into()))
}

fn task_enabled(path: &str) -> Option<bool> {
    // The XML is the same in every language, the table output is not.
    let out = cmd::run(&system32("schtasks.exe"), &["/Query", "/TN", path, "/XML"], Encoding::Oem).ok()?;
    if out.code != 0 {
        return None;
    }
    let settings = out.text.split("<Settings>").nth(1)?.split("</Settings>").next()?;
    Some(!settings.contains("<Enabled>false</Enabled>"))
}

fn set_task(path: &str, enabled: bool) -> Result<()> {
    let flag = if enabled { "/ENABLE" } else { "/DISABLE" };
    let out = cmd::run(&system32("schtasks.exe"), &["/Change", "/TN", path, flag], Encoding::Oem)?;
    if out.code == 0 { Ok(()) } else { Err(Error::Command(out.text)) }
}

/// `None`: the thing this action changes does not exist here.
fn action_applied(a: &Action) -> Option<bool> {
    match *a {
        Action::Dword(h, p, n, v) => Some(registry::read_dword(h, p, n) == Some(v)),
        Action::Choice(h, p, n, on, _) => Some(registry::read(h, p, n).ok().flatten().is_some_and(|r| on.is(&r))),
        Action::Service(n) => services::start_type(n).ok().map(|s| s == StartType::Disabled),
        Action::Task(p) => task_enabled(p).map(|e| !e),
    }
}

pub fn state(t: &Tweak) -> TweakState {
    let known: Vec<bool> = t.actions.iter().filter_map(action_applied).collect();
    TweakState {
        id: t.id.into(),
        group: t.group.into(),
        recommended: t.recommended,
        admin: t.admin(),
        applied: !known.is_empty() && known.iter().all(|&a| a),
        available: !known.is_empty(),
    }
}

pub fn list() -> Vec<TweakState> {
    use rayon::prelude::*;
    TWEAKS.par_iter().map(state).collect()
}

pub fn preferences() -> Vec<TweakState> {
    PREFERENCES.iter().map(state).collect()
}

/// All or nothing: if one step fails, the steps before it are put back.
pub fn apply(id: &str) -> Result<Before> {
    let t = find(id)?;
    let mut before = Before::default();
    let set = |h, p, n, value: Raw, before: &mut Before| {
        let old = registry::capture(h, p, n)?;
        registry::write(&Snapshot { value: Some(value), ..old.clone() })?;
        before.values.push(old);
        Ok(())
    };
    for a in t.actions {
        let step = match *a {
            Action::Dword(h, p, n, v) => set(h, p, n, Raw::dword(v), &mut before),
            Action::Choice(h, p, n, on, _) => set(h, p, n, on.raw(), &mut before),
            Action::Service(n) => services::start_type(n).and_then(|old| {
                services::set_start_type(n, StartType::Disabled)?;
                before.services.push((n.into(), old));
                // Already disabled for the next boot; a refusal to stop now is not a failure.
                let _ = services::set_running(n, false);
                Ok(())
            }),
            Action::Task(p) => match task_enabled(p) {
                Some(old) => set_task(p, false).map(|_| before.tasks.push((p.into(), old))),
                None => Ok(()),
            },
        };
        if let Err(e) = step {
            let _ = revert(id, &before);
            return Err(e);
        }
    }
    Ok(before)
}

/// Rejects anything this tweak does not own: `before` may come from a file the user can edit.
fn validate(t: &Tweak, before: &Before) -> Result<()> {
    let owns_value = |s: &Snapshot| {
        t.actions.iter().any(|a| matches!(*a, Action::Dword(h, p, n, _) | Action::Choice(h, p, n, ..) if h == s.hive && p == s.path && n == s.name))
    };
    let owns_service = |n: &str| t.actions.iter().any(|a| matches!(*a, Action::Service(s) if s == n));
    let owns_task = |n: &str| t.actions.iter().any(|a| matches!(*a, Action::Task(s) if s == n));
    let ok = before.values.iter().all(owns_value)
        && before.services.iter().all(|(n, _)| owns_service(n))
        && before.tasks.iter().all(|(n, _)| owns_task(n));
    if ok { Ok(()) } else { Err(Error::Blocked(t.id.into())) }
}

pub fn revert(id: &str, before: &Before) -> Result<()> {
    validate(find(id)?, before)?;
    let mut first_error = None;
    let mut keep = |r: Result<()>| {
        if let Err(e) = r {
            first_error.get_or_insert(e);
        }
    };
    before.values.iter().rev().for_each(|v| keep(registry::write(v)));
    for (n, s) in &before.services {
        keep(services::set_start_type(n, *s));
        if matches!(s, StartType::Auto | StartType::AutoDelayed) {
            keep(services::set_running(n, true));
        }
    }
    before.tasks.iter().for_each(|(p, e)| keep(set_task(p, *e)));
    first_error.map_or(Ok(()), Err)
}

/// For a switch that was already on before this app existed: back to the Windows default.
pub fn windows_default(id: &str) -> Result<Before> {
    let mut b = Before::default();
    for a in find(id)?.actions {
        match *a {
            Action::Dword(hive, p, n, _) => {
                b.values.push(Snapshot { hive, path: p.into(), name: n.into(), value: None })
            }
            Action::Choice(hive, p, n, _, off) => {
                b.values.push(Snapshot { hive, path: p.into(), name: n.into(), value: Some(off.raw()) })
            }
            Action::Service(n) => b.services.push((n.into(), StartType::Auto)),
            Action::Task(p) => {
                if task_enabled(p).is_some() {
                    b.tasks.push((p.into(), true))
                }
            }
        }
    }
    Ok(b)
}

/// Lets the running desktop pick up a changed preference. Without it most of them wait for the next sign-in.
pub fn announce(id: &str) {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::Accessibility::{STICKYKEYS, STICKYKEYS_FLAGS};
    use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{PCWSTR, w};

    let number = |path, name| -> Option<i32> {
        let raw = registry::read(Hkcu, path, name).ok().flatten()?;
        text(&raw)?.trim().parse().ok()
    };
    let tell = |what: PCWSTR| unsafe {
        let text = LPARAM(what.as_ptr() as isize);
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), text, SMTO_ABORTIFHUNG, 500, None);
    };
    match id {
        "no_mouse_acceleration" => {
            let all = [number(MOUSE, "MouseThreshold1"), number(MOUSE, "MouseThreshold2"), number(MOUSE, "MouseSpeed")];
            if let [Some(a), Some(b), Some(c)] = all {
                let mut v = [a, b, c];
                let _ = unsafe { SystemParametersInfoW(SPI_SETMOUSE, 0, Some(v.as_mut_ptr() as _), SPIF_SENDCHANGE) };
            }
        }
        "no_sticky_keys" => {
            if let Some(flags) = number(STICKY, "Flags") {
                let size = size_of::<STICKYKEYS>() as u32;
                let mut k = STICKYKEYS { cbSize: size, dwFlags: STICKYKEYS_FLAGS(flags as u32) };
                let _ = unsafe { SystemParametersInfoW(SPI_SETSTICKYKEYS, size, Some(&raw mut k as _), SPIF_SENDCHANGE) };
            }
        }
        "dark_mode" => tell(w!("ImmersiveColorSet")),
        _ => match find(id).map(|t| t.group) {
            Ok("taskbar") => tell(w!("TraySettings")),
            Ok("explorer") => unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) },
            _ => {}
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_never_touches_protection() {
        let mut ids = std::collections::HashSet::new();
        for t in all() {
            assert!(ids.insert(t.id));
            for a in t.actions {
                let text = format!("{a:?}").to_lowercase();
                for bad in ["defender", "smartscreen", "firewall", "enablelua", "windowsupdate", "wuauserv", "wscsvc"] {
                    assert!(!text.contains(bad), "{}: {text}", t.id);
                }
                if let Action::Service(n) = a {
                    assert!(!services::is_locked(n));
                }
            }
        }
    }

    #[test]
    fn apply_and_revert_restore_the_old_value() {
        // HKCU only, so it runs without administrator rights.
        let id = "language_list";
        let before_all = apply(id).unwrap();
        let on = state(find(id).unwrap()).applied;
        revert(id, &before_all).unwrap();
        let s = &before_all.values[0];
        assert!(on);
        assert_eq!(registry::read(s.hive, &s.path, &s.name).unwrap(), s.value);
    }

    #[test]
    fn text_values_match_with_and_without_the_closing_zero() {
        let v = Val::S("506");
        let mut raw = v.raw();
        assert!(v.is(&raw));
        raw.bytes.truncate(6);
        assert!(v.is(&raw));
        assert!(!v.is(&Raw::string("5060")) && !v.is(&Raw::string("510")) && !v.is(&Raw::dword(506)));
        // The shortcut bit decides, not the exact number: the other bits differ from PC to PC.
        let sticky = Val::Without(4, "506");
        assert!(sticky.is(&Raw::string("498")) && sticky.is(&Raw::string("506")));
        assert!(!sticky.is(&Raw::string("510")) && !sticky.is(&Raw::string("x")));
    }

    #[test]
    fn preferences_stay_out_of_the_recommendations() {
        for t in PREFERENCES {
            assert!(!t.recommended && is_preference(t.id), "{}", t.id);
            // Registry only, and one hive: the helper may run as another user.
            let user = t.actions.iter().filter(|a| matches!(a, Action::Dword(Hkcu, ..) | Action::Choice(Hkcu, ..))).count();
            assert!(user == 0 || user == t.actions.len(), "{}", t.id);
        }
        assert!(!is_preference("tips"));
    }

    #[test]
    fn switching_off_what_we_did_not_switch_on_writes_the_windows_value() {
        let b = windows_default("show_extensions").unwrap();
        assert_eq!(b.values[0].value, Some(Raw::dword(1)));
        assert_eq!(windows_default("no_widgets").unwrap().values[0].value, None);
    }

    #[test]
    fn revert_refuses_foreign_values() {
        let evil = Before {
            values: vec![Snapshot {
                hive: Hklm,
                path: r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run".into(),
                name: "x".into(),
                value: Some(Raw::string("evil.exe")),
            }],
            ..Default::default()
        };
        assert!(matches!(revert("telemetry_level", &evil), Err(Error::Blocked(_))));
        let svc = Before { services: vec![("Spooler".into(), StartType::Disabled)], ..Default::default() };
        assert!(matches!(revert("telemetry_service", &svc), Err(Error::Blocked(_))));
    }
}
