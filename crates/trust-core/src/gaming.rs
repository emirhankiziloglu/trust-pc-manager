//! Profiles and the game booster. A profile is a set of reversible changes; leaving it puts every value back that
//! nobody else changed in the meantime. There is no promise of extra FPS: that is what the measurements are for.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

use crate::changes::{Change, Record, Restored, Store};
use crate::display::{self, HdrChange, Mode as ScreenMode, ModeChange};
use crate::power::{self, Mode, PowerState};
use crate::registry::{self, Hive, Raw, Snapshot};
use crate::tuning::{self, ProcessId, Quiet};
use crate::util::{data_dir, now_ms};
use crate::{Error, Result, audio, monitor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    Balanced,
    Gaming,
    Work,
    Battery,
}

/// What a game gets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Balanced,
    Competitive,
    Maximum,
    OpenWorld,
    Streaming,
    BatterySaver,
    /// The user's own switches. Also what an older version's settings mean.
    #[default]
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GamingOptions {
    pub best_power: bool,
    pub save_power: bool,
    pub game_mode: bool,
    pub no_recording: bool,
    pub mute_notifications: bool,
    /// Highest refresh rate the screen has at the resolution in use.
    pub max_refresh: bool,
    /// Turn background programs down while they use a lot of processor time.
    pub background: bool,
    pub quiet: Quiet,
    /// Programs the user wants closed while gaming, for example `onedrive.exe`.
    pub close: Vec<String>,
    /// Programs the user wants paused while gaming.
    pub suspend: Vec<String>,
}

impl Default for GamingOptions {
    fn default() -> Self {
        Self {
            best_power: true,
            save_power: false,
            game_mode: true,
            no_recording: false,
            mute_notifications: true,
            max_refresh: false,
            background: true,
            quiet: Quiet::default(),
            close: vec![],
            suspend: vec![],
        }
    }
}

impl Preset {
    /// `own` are the user's switches. Their program lists count for every preset but the mild ones.
    pub fn options(self, own: &GamingOptions) -> GamingOptions {
        let lists = |o: GamingOptions| GamingOptions {
            close: own.close.clone(),
            suspend: own.suspend.clone(),
            ..o
        };
        let base = GamingOptions::default();
        match self {
            Preset::Custom => own.clone(),
            Preset::Balanced => GamingOptions {
                best_power: false,
                quiet: Quiet {
                    memory: false,
                    disk: false,
                    ..base.quiet
                },
                ..base
            },
            Preset::Competitive => lists(GamingOptions {
                no_recording: true,
                max_refresh: true,
                ..base
            }),
            Preset::Maximum => lists(GamingOptions {
                no_recording: true,
                ..base
            }),
            Preset::OpenWorld => GamingOptions {
                no_recording: true,
                ..base
            },
            // Recording stays, and nothing gets throttled that a stream may depend on.
            Preset::Streaming => GamingOptions {
                quiet: Quiet {
                    eco: false,
                    disk: false,
                    ..base.quiet
                },
                ..base
            },
            Preset::BatterySaver => GamingOptions {
                best_power: false,
                save_power: true,
                no_recording: true,
                ..base
            },
        }
    }
}

/// Screen and sound a game wants. Everything empty: leave them alone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wish {
    /// `None`: the main screen.
    pub screen: Option<String>,
    pub make_main: bool,
    pub mode: Option<ScreenMode>,
    pub hdr: Option<bool>,
    pub sound: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Boost {
    pub preset: Preset,
    pub options: GamingOptions,
    pub wish: Wish,
    pub game: Option<GameRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GamingState {
    pub profile: Profile,
    pub since: u64,
    /// Switched on by a detected game or by the battery, so it also ends by itself.
    pub automatic: bool,
    // What versions up to 0.1.6 wrote. Only ever read.
    #[serde(default)]
    pub power: Option<PowerState>,
    #[serde(default)]
    pub values: Vec<Snapshot>,
    #[serde(default)]
    pub closed: Vec<PathBuf>,
    #[serde(default)]
    pub preset: Preset,
    #[serde(default)]
    pub game: Option<GameRef>,
    #[serde(default)]
    pub changes: Vec<Change>,
    /// The app that made the changes. Once it is gone, nobody looks after paused programs any more.
    #[serde(default)]
    pub owner: Option<ProcessId>,
    /// The profile is over, but these changes could not be put back yet.
    #[serde(default)]
    pub over: bool,
    /// Wishes that did not work out, for example a refresh rate the screen refused.
    #[serde(default)]
    pub notes: Vec<String>,
}

impl Record for GamingState {
    fn changes(&mut self) -> &mut Vec<Change> {
        &mut self.changes
    }
    fn since(&self) -> u64 {
        self.since
    }
}

impl GamingState {
    fn new(profile: Profile, automatic: bool) -> Self {
        Self {
            profile,
            since: now_ms(),
            automatic,
            power: None,
            values: vec![],
            closed: vec![],
            preset: Preset::Custom,
            game: None,
            changes: vec![],
            owner: tuning::identify(std::process::id()).ok().map(|p| p.0),
            over: false,
            notes: vec![],
        }
    }
    fn is_empty(&self) -> bool {
        self.changes.is_empty()
            && self.values.is_empty()
            && self.power.is_none()
            && self.closed.is_empty()
    }
}

const GAME_MODE: (&str, &str) = (r"Software\Microsoft\GameBar", "AutoGameModeEnabled");
const DVR: (&str, &str) = (r"System\GameConfigStore", "GameDVR_Enabled");
const CAPTURE: (&str, &str) = (r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled");
const TOASTS: (&str, &str) = (r"Software\Microsoft\Windows\CurrentVersion\PushNotifications", "ToastEnabled");

fn store() -> Store {
    Store {
        dir: data_dir(),
        name: "profile",
    }
}

fn load() -> Option<GamingState> {
    store().load()
}

/// Kept on disk, so a crash or a reboot does not lose the values to put back.
pub fn active() -> Option<GamingState> {
    load().filter(|s| !s.over)
}

/// Changes of an ended profile that Windows refused to take back so far.
pub fn unfinished() -> usize {
    load().filter(|s| s.over).map_or(0, |s| s.changes.len())
}

/// What a profile sets, as compared with how things are right now. Nothing in here has happened yet, so this is
/// also the preview. What already is as wanted does not appear.
pub fn plan(profile: Profile, b: &Boost) -> Result<Vec<Change>> {
    let o = &b.options;
    let (mode, wanted) = match profile {
        Profile::Balanced => (None, vec![]),
        Profile::Work => (Some(Mode::BestPerformance), vec![]),
        Profile::Battery => (Some(Mode::BestEfficiency), vec![(DVR, 0), (CAPTURE, 0)]),
        Profile::Gaming => {
            let mut v = vec![];
            if o.game_mode {
                v.push((GAME_MODE, 1));
            }
            if o.no_recording {
                v.extend([(DVR, 0), (CAPTURE, 0)]);
            }
            if o.mute_notifications {
                v.push((TOASTS, 0));
            }
            let power = match (o.best_power, o.save_power) {
                (_, true) => Some(Mode::BestEfficiency),
                (true, _) => Some(Mode::BestPerformance),
                _ => None,
            };
            (power, v)
        }
    };
    let mut out = vec![];
    for ((path, name), v) in wanted {
        let before = registry::capture(Hive::Hkcu, path, name)?;
        let after = Some(Raw::dword(v));
        // Windows treats a missing Game Mode, recording or notification value as "on".
        if before.value != after && !(before.value.is_none() && v == 1) {
            out.push(Change::Value { before, after });
        }
    }
    if let Some(m) = mode {
        let (plan, overlay) = power::wanted(m)?;
        if let Some(after) = plan {
            out.push(Change::PowerPlan {
                before: power::plan_id()?,
                after,
            });
        }
        if let (Some(after), Some(before)) = (overlay, power::mode_id())
            && before != after
        {
            out.push(Change::PowerMode { before, after });
        }
    }
    if profile == Profile::Gaming {
        out.extend(comfort(b));
    }
    Ok(out)
}

/// One line of the preview. The UI has a text for every `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub kind: &'static str,
    pub name: String,
    pub before: String,
    pub after: String,
}

/// The very same list that [`activate`] works through, in words.
pub fn preview(b: &Boost) -> Result<Vec<Step>> {
    let screens = display::screens();
    let sounds = audio::devices().unwrap_or_default();
    let screen = |id: &str| {
        screens
            .iter()
            .find(|s| s.id == id)
            .map_or(String::new(), |s| s.name.clone())
    };
    let sound = |id: &str| {
        sounds
            .iter()
            .find(|s| s.id == id)
            .map_or(String::new(), |s| s.name.clone())
    };
    let mode = |m: &ScreenMode| format!("{} × {}, {} Hz", m.width, m.height, m.hz);
    let step = |kind, name: String, before: String, after: String| Step {
        kind,
        name,
        before,
        after,
    };
    let none = String::new;
    let mut out: Vec<Step> = vec![];
    for c in plan(Profile::Gaming, b)? {
        let s = match c {
            Change::Value { before, .. } if before.name == GAME_MODE.1 => {
                step("game_mode", none(), none(), none())
            }
            Change::Value { before, .. } if before.name == TOASTS.1 => {
                step("notifications", none(), none(), none())
            }
            Change::Value { .. } => step("recording", none(), none(), none()),
            Change::PowerPlan { .. } | Change::PowerMode { .. } => step(
                if b.options.save_power {
                    "power_save"
                } else {
                    "power"
                },
                none(),
                none(),
                none(),
            ),
            Change::Closed { exe } => step(
                "close",
                exe.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                none(),
                none(),
            ),
            Change::Mode(m) => step("mode", screen(&m.screen), mode(&m.before), mode(&m.after)),
            Change::Hdr(h) => step(
                if h.after { "hdr_on" } else { "hdr_off" },
                screen(&h.screen),
                none(),
                none(),
            ),
            Change::MainScreen { before, after } => {
                step("main_screen", none(), screen(&before), screen(&after))
            }
            Change::Sound { before, after } => step("sound", none(), sound(&before), sound(&after)),
            Change::Level { .. } | Change::Suspended { .. } => continue,
        };
        // Recording and power are two settings each, but one thing to a person.
        if !out.contains(&s) {
            out.push(s);
        }
    }
    if b.options.background {
        out.push(step("background", none(), none(), none()));
    }
    out.extend(
        b.options
            .suspend
            .iter()
            .map(|n| step("pause", n.clone(), none(), none())),
    );
    Ok(out)
}

/// Screen, sound and programs to close: nice to have, so a failure here does not stop the rest.
fn comfort(b: &Boost) -> Vec<Change> {
    let (mut out, w) = (vec![], &b.wish);
    if let (Some(after), Some(before)) = (&w.sound, w.sound.as_ref().and_then(|_| audio::current()))
        && *after != before
    {
        out.push(Change::Sound {
            before,
            after: after.clone(),
        });
    }
    let touches_screen =
        b.options.max_refresh || w.mode.is_some() || w.hdr.is_some() || w.make_main;
    let screens = if touches_screen {
        display::screens()
    } else {
        vec![]
    };
    let main = screens.iter().find(|s| s.primary);
    if let Some(s) = screens
        .iter()
        .find(|s| w.screen.as_ref().map_or(s.primary, |id| *id == s.id))
    {
        if w.make_main
            && let Some(m) = main.filter(|m| m.id != s.id)
        {
            out.push(Change::MainScreen {
                before: m.id.clone(),
                after: s.id.clone(),
            });
        }
        let fast = || {
            display::faster_rate(s)
                .filter(|_| b.options.max_refresh)
                .map(|hz| ScreenMode { hz, ..s.mode })
        };
        if let Some(after) = w.mode.or_else(fast).filter(|m| *m != s.mode) {
            out.push(Change::Mode(ModeChange {
                screen: s.id.clone(),
                before: s.mode,
                after,
            }));
        }
        if let (Some(after), Some(before)) = (w.hdr, s.hdr)
            && after != before
        {
            out.push(Change::Hdr(HdrChange {
                screen: s.id.clone(),
                before,
                after,
            }));
        }
    }
    out.extend(
        monitor::find_programs(&b.options.close)
            .into_iter()
            .map(|exe| Change::Closed { exe }),
    );
    out
}

pub fn activate(profile: Profile, b: &Boost, automatic: bool) -> Result<Option<GamingState>> {
    let s = store();
    let _lock = s.lock()?;
    let mut left = vec![];
    if let Some(mut old) = load() {
        end(&s, &mut old)?;
        // Still not possible to put back: stays on record under the new profile.
        left = old.changes;
    }
    if profile == Profile::Balanced {
        return Ok(None);
    }
    let mut state = GamingState {
        preset: b.preset,
        game: b.game.clone(),
        changes: left,
        ..GamingState::new(profile, automatic)
    };
    s.save(&state)?;
    // Before the first change.
    watch(true);
    for change in plan(profile, b)? {
        let label = change.label();
        let needed = matches!(
            change,
            Change::Value { .. } | Change::PowerPlan { .. } | Change::PowerMode { .. }
        );
        if let Err(e) = s.make(&mut state, change) {
            if needed {
                end(&s, &mut state)?;
                return Err(e);
            }
            state.notes.push(format!("{label}: {e}"));
        }
    }
    s.save(&state)?;
    Ok(Some(state))
}

/// Puts everything back. The record goes only when nothing is left in it.
fn end(s: &Store, state: &mut GamingState) -> Result<Restored> {
    let mut out = s.restore(state)?;
    for v in std::mem::take(&mut state.values).into_iter().rev() {
        match registry::write(&v) {
            Ok(()) => out.restored += 1,
            Err(e) => {
                out.failed.push((v.name.clone(), e.to_string()));
                state.values.insert(0, v);
            }
        }
    }
    if let Some(p) = state.power.take() {
        match power::restore(&p) {
            Ok(()) => out.restored += 1,
            Err(e) => {
                out.failed.push(("power mode".into(), e.to_string()));
                state.power = Some(p);
            }
        }
    }
    for exe in state.closed.drain(..).filter(|e| e.is_file()) {
        let _ = std::process::Command::new(&exe)
            .current_dir(exe.parent().unwrap_or(&exe))
            .spawn();
    }
    if state.is_empty() {
        s.remove()?;
        watch(false);
    } else {
        state.over = true;
        s.save(state)?;
    }
    Ok(out)
}

/// Ends the profile, or tries again what did not work the last time.
pub fn deactivate() -> Result<Restored> {
    let s = store();
    let _lock = s.lock()?;
    let mut state = load().ok_or_else(|| Error::NotFound("active profile".into()))?;
    end(&s, &mut state)
}

/// One more change while a game runs. `false` when the profile has ended in the meantime.
pub fn add(change: Change) -> Result<bool> {
    let s = store();
    let _lock = s.lock()?;
    match active() {
        Some(mut state) if state.profile == Profile::Gaming => {
            s.make(&mut state, change).map(|_| true)
        }
        _ => Ok(false),
    }
}

/// Puts back what was done to these processes, for example because the user switched to that program.
pub fn release(which: impl Fn(&ProcessId) -> bool) -> Result<Restored> {
    let s = store();
    let _lock = s.lock()?;
    let Some(mut state) = active() else {
        return Ok(Restored::default());
    };
    s.restore_where(&mut state, false, |c| c.process().is_some_and(&which))
}

/// The app is gone, or going. Paused and slowed down programs never outlive it; a boost and a
/// profile that would end by itself end now. Work and Battery stay when the user chose them.
fn settle(s: &Store, mut state: GamingState) -> Result<()> {
    // A boost needs the app to look after it, so it ends with the app however it was started.
    if state.automatic || state.over || state.profile == Profile::Gaming {
        end(s, &mut state)?;
    } else {
        s.restore_where(&mut state, false, |c| c.process().is_some())?;
    }
    Ok(())
}

/// Called when the app closes, by the watchdog when the app died, and at the next start in case both were gone.
/// Does nothing while another living copy of the app owns the profile.
pub fn app_ended() -> Result<()> {
    let s = store();
    let _lock = s.lock()?;
    match load() {
        Some(state)
            if state
                .owner
                .as_ref()
                .is_none_or(|o| o.pid == std::process::id() || !tuning::is_alive(o)) =>
        {
            settle(&s, state)
        }
        _ => Ok(()),
    }
}

static GUARD: Mutex<(bool, Option<std::process::Child>)> = Mutex::new((false, None));

/// From now on a small second process waits next to every active profile, in case this one dies.
pub fn use_watchdog() {
    GUARD.lock().unwrap().0 = true;
}

fn watch(on: bool) {
    use std::os::windows::process::CommandExt;
    let mut g = GUARD.lock().unwrap();
    if !on {
        if let Some(mut c) = g.1.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    } else if g.0
        && g.1
            .as_mut()
            .is_none_or(|c| !matches!(c.try_wait(), Ok(None)))
        && let Ok(exe) = std::env::current_exe()
    {
        let mut c = std::process::Command::new(exe);
        c.args(["--watchdog", &std::process::id().to_string()])
            .creation_flags(0x0800_0000);
        g.1 = c.spawn().ok();
    }
}

/// Entry point of `--watchdog`: waits for the app to end, however that happens.
pub fn watchdog(pid: u32) -> Result<()> {
    let (app, exe) = tuning::identify(pid)?;
    if exe != std::env::current_exe()? {
        return Err(Error::Blocked(app.name));
    }
    while !tuning::wait_end(&app, u32::MAX - 1) {}
    app_ended()
}

/// What the battery automation wants right now. `None` means "leave things as they are".
pub fn decide(
    auto: &crate::settings::Automation,
    on_battery: Option<bool>,
    now: Option<&GamingState>,
) -> Option<Profile> {
    let want = if auto.battery_saver && on_battery == Some(true) {
        Profile::Battery
    } else {
        Profile::Balanced
    };
    match now {
        // Neither a profile the user picked by hand nor a running game is replaced.
        Some(s) if !s.automatic || s.profile == Profile::Gaming || s.profile == want => None,
        None if want == Profile::Balanced => None,
        _ => Some(want),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Automation;

    fn state(profile: Profile, automatic: bool) -> GamingState {
        GamingState::new(profile, automatic)
    }

    #[test]
    fn battery_decisions() {
        let a = Automation {
            battery_saver: true,
            ..Default::default()
        };
        assert_eq!(decide(&a, Some(true), None), Some(Profile::Battery));
        assert_eq!(
            decide(&a, Some(true), Some(&state(Profile::Gaming, true))),
            None
        );
        assert_eq!(
            decide(&a, Some(false), Some(&state(Profile::Battery, true))),
            Some(Profile::Balanced)
        );
        assert_eq!(
            decide(&a, Some(false), Some(&state(Profile::Battery, false))),
            None
        );
        assert_eq!(decide(&a, Some(false), None), None);
        assert_eq!(decide(&Automation::default(), Some(true), None), None);
    }

    #[test]
    fn every_option_off_changes_nothing() {
        let options = GamingOptions {
            best_power: false,
            game_mode: false,
            mute_notifications: false,
            background: false,
            ..Default::default()
        };
        assert_eq!(
            plan(
                Profile::Gaming,
                &Boost {
                    options,
                    ..Default::default()
                }
            )
            .unwrap(),
            vec![]
        );
        assert_eq!(plan(Profile::Balanced, &Boost::default()).unwrap(), vec![]);
    }

    #[test]
    fn records_of_older_versions_still_load() {
        let old = r#"{"profile":"gaming","since":5,"automatic":false,"power":{"plan":"381b4222f69441f09685ff5bb260df2e","mode":null},
            "values":[],"closed":["C:\\a.exe"]}"#;
        let s: GamingState = serde_json::from_str(old).unwrap();
        assert!(s.power.is_some() && s.changes.is_empty() && !s.over && s.owner.is_none());
        let o: GamingOptions =
            serde_json::from_str(r#"{"best_power":false,"close":["x.exe"]}"#).unwrap();
        assert!(!o.best_power && o.game_mode && o.close == ["x.exe"]);
    }

    #[test]
    fn mild_presets_do_not_use_the_program_lists() {
        let own = GamingOptions {
            close: vec!["a.exe".into()],
            suspend: vec!["b.exe".into()],
            ..Default::default()
        };
        assert!(
            Preset::Balanced.options(&own).close.is_empty()
                && Preset::Streaming.options(&own).suspend.is_empty()
        );
        assert_eq!(Preset::Maximum.options(&own).suspend, own.suspend);
        assert!(!Preset::Streaming.options(&own).no_recording);
        assert_eq!(Preset::Custom.options(&own), own);
    }
}
