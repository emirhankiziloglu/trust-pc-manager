//! Privacy switches. Every one can be put back to exactly the value it had.
//! Nothing here touches Defender, SmartScreen, the firewall, UAC or Windows Update.

use serde::{Deserialize, Serialize};

use crate::cmd::{self, Encoding};
use crate::registry::{self, Hive, Raw, Snapshot};
use crate::services::{self, StartType};
use crate::util::system32;
use crate::{Error, Result};
use Hive::*;

#[derive(Debug, Clone, Copy)]
enum Action {
    Dword(Hive, &'static str, &'static str, u32),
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
        self.actions.iter().any(|a| !matches!(a, Action::Dword(Hkcu, ..)))
    }
}

const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const SYS: &str = r"SOFTWARE\Policies\Microsoft\Windows\System";

macro_rules! tweak {
    ($id:literal, $group:literal, $rec:literal, $($a:expr),+ $(,)?) => {
        Tweak { id: $id, group: $group, recommended: $rec, actions: &[$($a),+] }
    };
}
use Action::{Dword as D, Service as S, Task as T};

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
];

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
    TWEAKS.iter().find(|t| t.id == id).ok_or_else(|| Error::NotFound(id.into()))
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

/// All or nothing: if one step fails, the steps before it are put back.
pub fn apply(id: &str) -> Result<Before> {
    let t = find(id)?;
    let mut before = Before::default();
    for a in t.actions {
        let step = match *a {
            Action::Dword(h, p, n, v) => registry::capture(h, p, n).and_then(|old| {
                registry::write(&Snapshot { value: Some(Raw::dword(v)), ..old.clone() })?;
                before.values.push(old);
                Ok(())
            }),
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
        t.actions.iter().any(|a| matches!(*a, Action::Dword(h, p, n, _) if h == s.hive && p == s.path && n == s.name))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_never_touches_protection() {
        let mut ids = std::collections::HashSet::new();
        for t in TWEAKS {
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
