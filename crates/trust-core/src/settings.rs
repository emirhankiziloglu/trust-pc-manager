use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::Result;
use crate::colors::{Format, default_formats};
use crate::gaming::{Boost, GameRef, Preset, Wish};
use crate::hotkeys::Shortcut;
use crate::library::Manual;
use crate::picker::Click;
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
    /// Boost while a game from the library, or one of `games`, runs.
    pub game_detect: bool,
    /// More games by executable name, for example `witcher3.exe`.
    pub games: Vec<String>,
    /// Switch to the Battery profile while on battery.
    pub battery_saver: bool,
}

/// What one game gets instead of the default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    /// Never boost this one.
    pub off: bool,
    /// `None`: the preset for all games.
    pub preset: Option<Preset>,
    pub wish: Wish,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Booster {
    pub preset: Preset,
    /// By game id.
    pub games: BTreeMap<String, GameSettings>,
    pub manual: Vec<Manual>,
    /// Programs the booster never touches.
    pub keep: Vec<String>,
    /// Programs that are turned down from the start, busy or not.
    pub always: Vec<String>,
    /// Record frame times while a game runs.
    pub measure: bool,
    pub overlay: bool,
    /// Where the connection test sends its packets.
    pub ping_host: String,
}

impl Default for Booster {
    fn default() -> Self {
        Self {
            preset: Preset::Custom,
            games: BTreeMap::new(),
            manual: vec![],
            keep: vec![],
            always: vec![],
            measure: true,
            overlay: false,
            ping_host: "1.1.1.1".into(),
        }
    }
}

impl Settings {
    /// What a game gets when it starts; `None` when the user switched it off for this game.
    pub fn boost(&self, game: Option<GameRef>) -> Option<Boost> {
        let own = game
            .as_ref()
            .and_then(|g| self.booster.games.get(&g.id))
            .cloned()
            .unwrap_or_default();
        let preset = own.preset.unwrap_or(self.booster.preset);
        (!own.off).then(|| Boost {
            preset,
            options: preset.options(&self.gaming),
            wish: own.wish,
            game,
        })
    }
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
pub struct Colors {
    pub enabled: bool,
    pub shortcut: Shortcut,
    /// The shortcut opens the editor instead of picking at once.
    pub open_editor: bool,
    pub left: Click,
    pub middle: Click,
    pub right: Click,
    /// Name of the format that is shown while picking and copied.
    pub format: String,
    pub show_name: bool,
    pub change_cursor: bool,
    pub editor_on_top: bool,
    pub formats: Vec<Format>,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            enabled: true,
            // Win + Shift + C, as in PowerToys.
            shortcut: Shortcut { ctrl: false, alt: false, shift: true, win: true, vk: 0x43 },
            open_editor: false,
            left: Click::Edit,
            middle: Click::Copy,
            right: Click::Close,
            format: "HEX".into(),
            show_name: false,
            change_cursor: false,
            editor_on_top: true,
            formats: default_formats(),
        }
    }
}

impl Colors {
    /// The chosen format; the first one when it is gone.
    pub fn template(&self) -> &str {
        let chosen = self.formats.iter().find(|f| f.name == self.format).or(self.formats.first());
        chosen.map_or("%Rex%Grx%Blx", |f| &f.template)
    }

    /// Every format needs a name of its own and something to write.
    pub fn check(&self) -> Result<()> {
        for (i, f) in self.formats.iter().enumerate() {
            let same = self.formats[..i].iter().any(|o| o.name.eq_ignore_ascii_case(&f.name));
            if same || f.name.trim().is_empty() || f.name.len() > 60 || f.template.trim().is_empty() || f.template.len() > 300 {
                return Err(crate::Error::Invalid(f.name.clone()));
            }
        }
        Ok(())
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
    /// The switches of the user's own preset.
    pub gaming: crate::gaming::GamingOptions,
    pub booster: Booster,
    /// Keep running in the tray when the window closes.
    pub tray: bool,
    pub start_with_windows: bool,
    /// Starting with Windows is the default. It is switched on once; after that the user decides.
    pub autostart_offered: bool,
    pub check_updates: bool,
    pub screenshots: Screenshots,
    pub colors: Colors,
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
            booster: Booster::default(),
            tray: false,
            start_with_windows: false,
            autostart_offered: false,
            check_updates: true,
            screenshots: Screenshots::default(),
            colors: Colors::default(),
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

    #[test]
    fn colour_formats_need_their_own_name() {
        let mut c = Colors::default();
        assert!(c.check().is_ok());
        assert_eq!(c.template(), "%Rex%Grx%Blx");
        c.format = "gone".into();
        assert_eq!(c.template(), "%Rex%Grx%Blx");
        c.formats[1].name = "hex".into();
        assert!(c.check().is_err());
    }

    #[test]
    fn a_game_can_have_its_own_preset_or_none() {
        let s: Settings = serde_json::from_str(r#"{"booster":{"preset":"balanced","games":{"a":{"off":true},"b":{"preset":"maximum"}}}}"#).unwrap();
        let get = |id: &str| {
            s.boost(Some(GameRef {
                id: id.into(),
                name: id.into(),
            }))
        };
        assert!(get("a").is_none());
        assert_eq!(get("b").unwrap().preset, Preset::Maximum);
        assert_eq!(get("c").unwrap().preset, Preset::Balanced);
        assert_eq!(s.boost(None).unwrap().preset, Preset::Balanced);
    }
}
