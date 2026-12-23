//! Profiles. A profile is a set of reversible changes; leaving it puts every value back.
//! It changes power mode, notifications and recording. It does not promise extra FPS.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::power::{self, Mode, PowerState};
use crate::registry::{self, Hive, Raw, Snapshot};
use crate::util::{data_dir, now_ms, write_atomic};
use crate::{Error, Result, monitor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Balanced,
    Gaming,
    Work,
    Battery,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GamingOptions {
    pub best_power: bool,
    pub game_mode: bool,
    pub no_recording: bool,
    pub mute_notifications: bool,
    /// Programs the user wants closed while gaming, for example `onedrive.exe`.
    pub close: Vec<String>,
}

impl Default for GamingOptions {
    fn default() -> Self {
        Self { best_power: true, game_mode: true, no_recording: false, mute_notifications: true, close: vec![] }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GamingState {
    pub profile: Profile,
    pub since: u64,
    /// Switched on by a detected game or by the battery, so it also ends by itself.
    pub automatic: bool,
    pub power: Option<PowerState>,
    pub values: Vec<Snapshot>,
    /// Closed programs, started again afterwards.
    pub closed: Vec<PathBuf>,
}

const GAME_MODE: (&str, &str) = (r"Software\Microsoft\GameBar", "AutoGameModeEnabled");
const DVR: (&str, &str) = (r"System\GameConfigStore", "GameDVR_Enabled");
const CAPTURE: (&str, &str) = (r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled");
const TOASTS: (&str, &str) = (r"Software\Microsoft\Windows\CurrentVersion\PushNotifications", "ToastEnabled");

fn file() -> PathBuf {
    data_dir().join("profile.json")
}

/// Kept on disk, so a crash or a reboot does not lose the values to put back.
pub fn active() -> Option<GamingState> {
    serde_json::from_slice(&std::fs::read(file()).ok()?).ok()
}

#[allow(clippy::type_complexity)]
fn plan(profile: Profile, opt: &GamingOptions) -> (Option<Mode>, Vec<((&'static str, &'static str), u32)>) {
    match profile {
        Profile::Balanced => (None, vec![]),
        Profile::Work => (Some(Mode::BestPerformance), vec![]),
        Profile::Battery => (Some(Mode::BestEfficiency), vec![(DVR, 0), (CAPTURE, 0)]),
        Profile::Gaming => {
            let mut v = vec![];
            if opt.game_mode {
                v.push((GAME_MODE, 1));
            }
            if opt.no_recording {
                v.extend([(DVR, 0), (CAPTURE, 0)]);
            }
            if opt.mute_notifications {
                v.push((TOASTS, 0));
            }
            (opt.best_power.then_some(Mode::BestPerformance), v)
        }
    }
}

pub fn activate(profile: Profile, opt: &GamingOptions, automatic: bool) -> Result<Option<GamingState>> {
    if active().is_some() {
        deactivate()?;
    }
    if profile == Profile::Balanced {
        return Ok(None);
    }
    let (mode, values) = plan(profile, opt);
    let mut state = GamingState { profile, since: now_ms(), automatic, power: None, values: vec![], closed: vec![] };
    let run = || -> Result<()> {
        for ((path, name), v) in values {
            let old = registry::capture(Hive::Hkcu, path, name)?;
            // Saved before the write, so there is no moment without a way back.
            state.values.push(old.clone());
            write_atomic(&file(), &serde_json::to_vec(&state)?)?;
            registry::write(&Snapshot { value: Some(Raw::dword(v)), ..old })?;
        }
        if let Some(m) = mode {
            state.power = Some(power::switch(m)?);
        }
        if profile == Profile::Gaming {
            state.closed = monitor::close_programs(&opt.close);
        }
        write_atomic(&file(), &serde_json::to_vec(&state)?)
    };
    if let Err(e) = run() {
        let _ = restore(&state);
        let _ = std::fs::remove_file(file());
        return Err(e);
    }
    Ok(Some(state))
}

fn restore(state: &GamingState) -> Result<()> {
    let mut result = Ok(());
    for v in state.values.iter().rev() {
        if let Err(e) = registry::write(v) {
            result = Err(e);
        }
    }
    if let Some(Err(e)) = state.power.as_ref().map(power::restore) {
        result = Err(e);
    }
    result
}

pub fn deactivate() -> Result<GamingState> {
    let state = active().ok_or_else(|| Error::NotFound("active profile".into()))?;
    restore(&state)?;
    for exe in state.closed.iter().filter(|e| e.is_file()) {
        let _ = std::process::Command::new(exe).current_dir(exe.parent().unwrap_or(exe)).spawn();
    }
    std::fs::remove_file(file())?;
    Ok(state)
}

/// What the automation wants right now. `None` means "leave things as they are".
pub fn decide(auto: &crate::settings::Automation, running: &[String], on_battery: Option<bool>, now: Option<&GamingState>) -> Option<Profile> {
    let gaming = auto.game_detect && auto.games.iter().any(|g| running.contains(&g.to_lowercase()));
    let want = if gaming {
        Profile::Gaming
    } else if auto.battery_saver && on_battery == Some(true) {
        Profile::Battery
    } else {
        Profile::Balanced
    };
    match now {
        // A profile the user picked by hand is never replaced.
        Some(s) if !s.automatic => None,
        Some(s) if s.profile == want => None,
        None if want == Profile::Balanced => None,
        _ => Some(want),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Automation;

    fn state(profile: Profile, automatic: bool) -> GamingState {
        GamingState { profile, since: 0, automatic, power: None, values: vec![], closed: vec![] }
    }

    #[test]
    fn automation_decisions() {
        let a = Automation { game_detect: true, games: vec!["Game.exe".into()], battery_saver: true };
        let run = vec!["game.exe".to_string()];
        assert_eq!(decide(&a, &run, None, None), Some(Profile::Gaming));
        assert_eq!(decide(&a, &run, Some(true), Some(&state(Profile::Battery, true))), Some(Profile::Gaming));
        assert_eq!(decide(&a, &run, None, Some(&state(Profile::Gaming, true))), None);
        assert_eq!(decide(&a, &[], None, Some(&state(Profile::Gaming, true))), Some(Profile::Balanced));
        assert_eq!(decide(&a, &[], None, Some(&state(Profile::Gaming, false))), None);
        assert_eq!(decide(&a, &[], Some(false), None), None);
        assert_eq!(decide(&Automation::default(), &run, Some(true), None), None);
    }

    #[test]
    fn every_option_off_changes_nothing() {
        let o = GamingOptions { best_power: false, game_mode: false, no_recording: false, mute_notifications: false, close: vec![] };
        assert_eq!(plan(Profile::Gaming, &o), (None, vec![]));
    }
}
