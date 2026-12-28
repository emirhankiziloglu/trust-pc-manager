//! Which background programs take processor time away from a game, and which of them must be left alone.

use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::changes::Change;
use crate::gaming::{self, GamingOptions};
use crate::tuning::{self, ProcessId, Quiet};
use crate::{audio, monitor, util};

/// Share of the whole processor, in percent, from which a program counts as heavy.
pub const HEAVY: f32 = 2.0;
/// Readings in a row before anything happens: a short burst is none of our business.
const ROUNDS: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    Windows,
    AntiCheat,
    Launcher,
    VoiceOrStream,
    Sound,
    Game,
    InFront,
    KeepList,
}

const ANTI_CHEAT: &[&str] = &[
    "easyanticheat",
    "eaanticheat",
    "beservice",
    "battleye",
    "vgc.exe",
    "vgtray",
    "vgk",
    "faceit",
    "esea",
    "pnkbstr",
    "xigncode",
    "xhunter",
    "gamemon",
    "npgg",
    "ncguard",
    "mhyprot",
    "sguard",
    "ace-",
    "anticheatexpert",
    "gameguard",
    "denuvo",
    "equ8",
    "uncheater",
    "randgrid",
];
const LAUNCHERS: &[&str] = &[
    "steam",
    "epicgameslauncher",
    "epicwebhelper",
    "epiconlineservices",
    "galaxyclient",
    "goggalaxy",
    "eadesktop",
    "eabackgroundservice",
    "ealauncher",
    "origin.exe",
    "upc.exe",
    "uplaywebcore",
    "ubisoftconnect",
    "ubisoftgamelauncher",
    "battle.net",
    "blizzard",
    "riotclient",
    "xboxpcapp",
    "xboxapp",
    "gamingservices",
    "gameinputsvc",
    "rockstar",
    "bethesda",
];
const VOICE: &[&str] = &[
    "discord",
    "teamspeak",
    "ts3client",
    "mumble",
    "ventrilo",
    "guilded",
    "skype",
    "teams",
    "zoom",
    "slack",
    "obs32",
    "obs64",
    "obs-browser",
    "streamlabs",
    "xsplit",
    "twitchstudio",
    "nvcontainer",
    "nvidia",
    "amdrsserv",
    "radeonsoftware",
    "msiafterburner",
    "rtss",
    "gamebar",
    "medal",
    "overwolf",
    "vrserver",
    "vrmonitor",
    "oculus",
];
const SOUND: &[&str] = &[
    "audiodg",
    "voicemeeter",
    "nahimic",
    "steelseries",
    "sonar",
    "wavelink",
    "rtkaud",
    "ravcpl",
    "equalizerapo",
    "asio",
    "dolby",
    "dts",
    "logi_lamparray",
    "lghub",
    "razer",
    "krisp",
];

/// Reasons that depend on the program alone.
pub fn protected(name: &str, path: &Path) -> Option<Why> {
    let n = name.to_lowercase();
    // The start of the name, or a word in it for vendors that put their name in front.
    let has = |list: &[&str]| {
        list.iter()
            .any(|k| n.starts_with(k) || (k.len() > 6 && n.contains(k)))
    };
    if monitor::is_critical(u32::MAX, &n)
        || n == "explorer.exe"
        || util::is_below(path, &util::system_root())
    {
        Some(Why::Windows)
    } else if has(ANTI_CHEAT) {
        Some(Why::AntiCheat)
    } else if has(LAUNCHERS) {
        Some(Why::Launcher)
    } else if has(VOICE) {
        Some(Why::VoiceOrStream)
    } else if has(SOUND) {
        Some(Why::Sound)
    } else {
        None
    }
}

/// The process that has the window in front.
pub fn foreground() -> Option<u32> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

#[derive(Debug, Clone, Serialize)]
pub struct Program {
    pub name: String,
    pub path: PathBuf,
    /// Percent of the whole processor, all processes of this program together.
    pub cpu: f32,
    pub memory: u64,
    pub processes: u32,
    pub protected: Option<Why>,
    /// Turned down right now.
    pub quiet: bool,
    pub paused: bool,
}

struct Proc {
    pid: u32,
    parent: Option<u32>,
    name: String,
    path: PathBuf,
    cpu: f32,
    memory: u64,
}

/// Looks at all processes now and then. Usage is always the average since the last look.
pub struct Watcher {
    sys: System,
    cores: f32,
    heavy: HashMap<u32, u8>,
    list: Vec<Proc>,
    at: Instant,
}

impl Default for Watcher {
    fn default() -> Self {
        let mut w = Self {
            sys: System::new(),
            cores: std::thread::available_parallelism().map_or(1, |n| n.get()) as f32,
            heavy: HashMap::new(),
            list: vec![],
            at: Instant::now(),
        };
        w.look();
        w
    }
}

/// What is going on around the game at this moment.
#[derive(Default)]
struct Scene {
    game: Vec<u32>,
    front: Option<PathBuf>,
    sound: Vec<u32>,
}

impl Watcher {
    /// For somebody who watches the list: never older than a second, never a share of less than one.
    pub fn look_if_old(&mut self) {
        if self.at.elapsed() >= Duration::from_secs(1) {
            self.look();
        }
    }

    pub fn look(&mut self) {
        self.at = Instant::now();
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .with_exe(UpdateKind::OnlyIfNotSet),
        );
        self.list = self
            .sys
            .processes()
            .values()
            .filter_map(|p| {
                Some(Proc {
                    pid: p.pid().as_u32(),
                    parent: p.parent().map(|x| x.as_u32()),
                    name: p.name().to_string_lossy().into_owned(),
                    path: p.exe()?.to_path_buf(),
                    cpu: p.cpu_usage() / self.cores,
                    memory: p.memory(),
                })
            })
            .collect();
    }

    /// The process and everything it started.
    fn tree(&self, root: u32) -> Vec<u32> {
        let mut out = vec![root];
        let mut i = 0;
        while i < out.len() {
            let parent = out[i];
            out.extend(
                self.list
                    .iter()
                    .filter(|p| p.parent == Some(parent) && p.pid != parent)
                    .map(|p| p.pid)
                    .filter(|c| !out.contains(c))
                    .collect::<Vec<_>>(),
            );
            i += 1;
        }
        out
    }

    /// Processes that run from below one of these folders.
    pub fn below(&self, dirs: &[PathBuf]) -> Vec<(u32, PathBuf)> {
        self.list
            .iter()
            .filter(|p| dirs.iter().any(|d| util::is_below(&p.path, d)))
            .map(|p| (p.pid, p.path.clone()))
            .collect()
    }

    fn scene(&self, games: &[u32]) -> Scene {
        let mut game: Vec<u32> = games.iter().flat_map(|g| self.tree(*g)).collect();
        game.sort_unstable();
        let front = foreground()
            .and_then(|f| self.list.iter().find(|p| p.pid == f))
            .map(|p| p.path.clone());
        Scene {
            game,
            front,
            sound: audio::active_pids(),
        }
    }

    fn why(&self, p: &Proc, s: &Scene, keep: &[String]) -> Option<Why> {
        if p.pid == std::process::id() || p.parent == Some(std::process::id()) {
            return Some(Why::Windows);
        }
        if s.game.contains(&p.pid) {
            return Some(Why::Game);
        }
        if keep.iter().any(|k| k.eq_ignore_ascii_case(&p.name)) {
            return Some(Why::KeepList);
        }
        if let Some(w) = protected(&p.name, &p.path) {
            return Some(w);
        }
        // Browsers and the like play sound in a helper process: the whole program counts.
        if self
            .list
            .iter()
            .any(|o| s.sound.contains(&o.pid) && o.path == p.path)
        {
            return Some(Why::Sound);
        }
        (s.front.as_ref() == Some(&p.path)).then_some(Why::InFront)
    }

    /// Makes the changes for this moment. Returns the programs that were newly turned down or paused.
    pub fn act(
        &mut self,
        games: &[u32],
        opt: &GamingOptions,
        keep: &[String],
        always: &[String],
        done: &[Change],
    ) -> Vec<String> {
        self.look();
        let scene = self.scene(games);
        // The user switched to a program we turned down, or it started to play sound: it gets everything back.
        let back: Vec<u32> = done
            .iter()
            .filter_map(|c| c.process())
            .filter(|id| {
                self.list
                    .iter()
                    .any(|p| p.pid == id.pid && self.why(p, &scene, keep).is_some())
            })
            .map(|id| id.pid)
            .collect();
        if !back.is_empty() {
            let _ = gaming::release(|id| back.contains(&id.pid));
        }
        let mut out = vec![];
        let mut heavy = HashMap::new();
        for p in &self.list {
            if self.why(p, &scene, keep).is_some()
                || done
                    .iter()
                    .filter_map(|c| c.process())
                    .any(|id| id.pid == p.pid)
            {
                continue;
            }
            let named = |l: &[String]| l.iter().any(|n| n.eq_ignore_ascii_case(&p.name));
            let pause = named(&opt.suspend);
            if p.cpu >= HEAVY {
                heavy.insert(
                    p.pid,
                    self.heavy.get(&p.pid).map_or(1, |n| n.saturating_add(1)),
                );
            }
            let due = opt.background
                && (named(always) || heavy.get(&p.pid).is_some_and(|n| *n >= ROUNDS));
            if (pause || due)
                && let Some(c) = change(p, pause, opt.quiet)
                && gaming::add(c).unwrap_or(false)
                && !out.contains(&p.name)
            {
                out.push(p.name.clone());
            }
        }
        self.heavy = heavy;
        out
    }

    /// Everything that runs in the user's session, grouped by program, busiest first.
    pub fn programs(&self, games: &[u32], keep: &[String], done: &[Change]) -> Vec<Program> {
        let scene = self.scene(games);
        let mut out: HashMap<&Path, Program> = HashMap::new();
        for p in &self.list {
            let e = out.entry(&p.path).or_insert_with(|| Program {
                name: p.name.clone(),
                path: p.path.clone(),
                cpu: 0.0,
                memory: 0,
                processes: 0,
                protected: None,
                quiet: false,
                paused: false,
            });
            e.cpu += p.cpu;
            e.memory += p.memory;
            e.processes += 1;
            e.protected = e.protected.or_else(|| self.why(p, &scene, keep));
            for c in done
                .iter()
                .filter(|c| c.process().is_some_and(|id| id.pid == p.pid))
            {
                e.quiet |= matches!(c, Change::Level { .. });
                e.paused |= matches!(c, Change::Suspended { .. });
            }
        }
        let mut v: Vec<Program> = out.into_values().collect();
        v.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
        v
    }

    /// Processor time of everything that is not the game, in percent.
    pub fn others_cpu(&self, games: &[u32]) -> f32 {
        let game: Vec<u32> = games.iter().flat_map(|g| self.tree(*g)).collect();
        self.list
            .iter()
            .filter(|p| !game.contains(&p.pid))
            .map(|p| p.cpu)
            .sum()
    }
}

fn change(p: &Proc, pause: bool, q: Quiet) -> Option<Change> {
    let (id, path): (ProcessId, _) = tuning::identify(p.pid).ok()?;
    // The number may belong to another program by now.
    if path != p.path {
        return None;
    }
    if pause {
        return Some(Change::Suspended { process: id });
    }
    let before = tuning::level(&id).ok()?;
    let after = tuning::quiet(&before, q);
    (after != before).then_some(Change::Level {
        process: id,
        before,
        after,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_must_be_left_alone() {
        let at = |n: &str| protected(n, &Path::new(r"C:\Program Files\x").join(n));
        assert_eq!(at("EasyAntiCheat_EOS.exe"), Some(Why::AntiCheat));
        assert_eq!(at("BEService_x64.exe"), Some(Why::AntiCheat));
        assert_eq!(at("steamwebhelper.exe"), Some(Why::Launcher));
        assert_eq!(at("Discord.exe"), Some(Why::VoiceOrStream));
        assert_eq!(at("obs64.exe"), Some(Why::VoiceOrStream));
        assert_eq!(at("NVIDIA Broadcast.exe"), Some(Why::VoiceOrStream));
        assert_eq!(at("voicemeeterpro.exe"), Some(Why::Sound));
        assert_eq!(at("lsass.exe"), Some(Why::Windows));
        assert_eq!(
            protected("SearchIndexer.exe", &util::system32("SearchIndexer.exe")),
            Some(Why::Windows)
        );
        for free in [
            "chrome.exe",
            "OneDrive.exe",
            "node.exe",
            "Dropbox.exe",
            "acrobat.exe",
            "7zFM.exe",
            "Spotify.exe",
        ] {
            assert_eq!(at(free), None, "{free}");
        }
    }

    #[test]
    fn game_tree_and_own_process() {
        let w = Watcher::default();
        let me = std::process::id();
        assert!(w.tree(me).contains(&me));
        let s = w.scene(&[]);
        let own = w.list.iter().find(|p| p.pid == me).unwrap();
        assert_eq!(w.why(own, &s, &[]), Some(Why::Windows));
        assert!(!w.programs(&[], &[], &[]).is_empty());
        assert!(w.others_cpu(&[]) >= 0.0);
    }
}
