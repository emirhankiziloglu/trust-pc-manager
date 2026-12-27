use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::Result;
use crate::hotkeys::Shortcut;
use crate::util::{data_dir, write_atomic};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Schedule {
    pub enabled: bool,
    pub frequency: Frequency,
    /// 0 = Sunday, used by `Weekly`.
    pub weekday: u8,
    /// 1..=28, used by `Monthly`.
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    /// Cleaning rules to run. Only low-risk rules without admin rights are ever accepted.
    pub rules: Vec<String>,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            enabled: false,
            frequency: Frequency::Weekly,
            weekday: 0,
            day: 1,
            hour: 12,
            minute: 0,
            rules: crate::cleaner::schedulable().iter().map(|r| r.id.clone()).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct Automation {
    /// Switch to the Gaming profile while one of `games` runs.
    pub game_detect: bool,
    /// Executable names, for example `witcher3.exe`.
    pub games: Vec<String>,
    /// Switch to the Battery profile while on battery.
    pub battery_saver: bool,
}


#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Screenshots {
    pub enabled: bool,
    pub shortcut: Shortcut,
    /// A second shortcut that copies the text in the chosen area.
    pub text_enabled: bool,
    pub text_shortcut: Shortcut,
    /// `None`: the Screenshots folder of Windows.
    pub folder: Option<PathBuf>,
    /// Copying also writes a file.
    pub save_copies: bool,
}

impl Default for Screenshots {
    fn default() -> Self {
        // Ctrl + Print Screen: Windows 11 keeps Print Screen alone for its own Snipping Tool.
        let shortcut = Shortcut { ctrl: true, alt: false, shift: false, win: false, vk: 0x2C };
        Self { enabled: true, shortcut, text_enabled: true, text_shortcut: Shortcut { shift: true, ..shortcut }, folder: None, save_copies: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `system`, `tr` or `en`.
    pub language: String,
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// `easy` or `expert`.
    pub mode: String,
    pub protected: Vec<PathBuf>,
    /// Move cleaned files to the Recycle Bin instead of deleting them.
    pub recycle_junk: bool,
    pub schedule: Schedule,
    pub automation: Automation,
    pub gaming: crate::gaming::GamingOptions,
    /// Keep running in the tray when the window closes.
    pub tray: bool,
    pub start_with_windows: bool,
    /// Starting with Windows is the default. It is switched on once; after that the user decides.
    pub autostart_offered: bool,
    pub check_updates: bool,
    pub screenshots: Screenshots,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "system".into(),
            theme: "system".into(),
            mode: "easy".into(),
            protected: vec![],
            recycle_junk: false,
            schedule: Schedule::default(),
            automation: Automation::default(),
            gaming: Default::default(),
            tray: false,
            start_with_windows: false,
            autostart_offered: false,
            check_updates: true,
            screenshots: Screenshots::default(),
        }
    }
}

fn file() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(s: &Settings) -> Result<()> {
    write_atomic(&file(), &serde_json::to_vec_pretty(s)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let s: Settings = serde_json::from_str(r#"{"language":"tr","schedule":{"hour":3}}"#).unwrap();
        assert_eq!(s.language, "tr");
        assert_eq!(s.schedule.hour, 3);
        assert_eq!(s.schedule.frequency, Frequency::Weekly);
        assert!(s.check_updates);
    }
}
