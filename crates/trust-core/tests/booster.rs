//! The booster from the outside, with a data folder and "games" of its own. Touches no setting of this PC: only the
//! processes that these tests start themselves.
#![cfg(all(windows, debug_assertions))]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, OnceLock};

use trust_core::background::Watcher;
use trust_core::booster::Engine;
use trust_core::changes::Change;
use trust_core::gaming::{self, Boost, GamingOptions, Preset, Profile};
use trust_core::library::Manual;
use trust_core::settings::Settings;
use trust_core::tuning::{self, ProcessId, Quiet};
use trust_core::{ops, util};

/// One data folder for this test program; the tests take turns.
fn data() -> (&'static Path, MutexGuard<'static, ()>) {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = tempfile::tempdir().unwrap();
        // Before any other thread of ours reads it.
        unsafe { std::env::set_var("TRUST_DATA_DIR", d.path()) };
        d
    });
    let _ = std::fs::remove_file(dir.path().join("profile.json"));
    (dir.path(), turn)
}

struct Program(u32, PathBuf);
impl Program {
    /// A copy of ping.exe under another name, waiting for a minute. Started through cmd.exe, because the booster
    /// leaves the children of its own process alone.
    fn new(dir: &Path, name: &str) -> Self {
        let exe = dir.join(name);
        std::fs::create_dir_all(dir).unwrap();
        std::fs::copy(util::system32("ping.exe"), &exe).unwrap();
        let line = format!("/c start \"\" /b \"{}\" -n 60 127.0.0.1", exe.display());
        Command::new(util::system32("cmd.exe"))
            .raw_arg(line)
            .stdout(Stdio::null())
            .creation_flags(0x0800_0000)
            .status()
            .unwrap();
        let pid = (0..50).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            Watcher::default()
                .below(&[dir.to_path_buf()])
                .first()
                .map(|p| p.0)
        });
        Self(pid.unwrap(), exe)
    }
    fn id(&self) -> ProcessId {
        tuning::identify(self.0).unwrap().0
    }
    fn stop(&mut self) {
        // Ours by path, so a reused number cannot hit anything else.
        if tuning::identify(self.0).is_ok_and(|(_, path)| path == self.1) {
            let _ = Command::new(util::system32("taskkill.exe"))
                .args(["/f", "/pid", &self.0.to_string()])
                .stdout(Stdio::null())
                .status();
        }
    }
}
impl Drop for Program {
    fn drop(&mut self) {
        self.stop();
    }
}

fn nothing_else() -> GamingOptions {
    GamingOptions {
        best_power: false,
        game_mode: false,
        mute_notifications: false,
        ..Default::default()
    }
}

fn settings(games: &[&Program]) -> Settings {
    let mut s = Settings {
        gaming: nothing_else(),
        ..Default::default()
    };
    s.automation.game_detect = true;
    s.booster.measure = false;
    s.booster.manual = games
        .iter()
        .map(|p| Manual {
            name: "Test game".into(),
            exe: p.1.clone(),
        })
        .collect();
    s
}

#[test]
fn a_game_quiets_the_background_and_gives_it_back() {
    let (dir, _turn) = data();
    let mut game = Program::new(&dir.join("a"), "testgame.exe");
    let (loud, paused) = (
        Program::new(&dir.join("b"), "loud-tool.exe"),
        Program::new(&dir.join("c"), "pause-tool.exe"),
    );
    let before = tuning::level(&loud.id()).unwrap();
    let mut s = settings(&[&game]);
    s.booster.always = vec!["loud-tool.exe".into()];
    s.gaming.suspend = vec!["pause-tool.exe".into()];
    let mut e = Engine::default();
    assert!(!e.busy());
    assert!(e.foreground(game.0, &s));
    assert!(
        !e.foreground(game.0, &s),
        "the same game does not start twice"
    );
    assert!(e.busy() && gaming::active().unwrap().automatic);
    for _ in 0..3 {
        e.tick(&s);
    }
    assert_eq!(
        tuning::level(&loud.id()).unwrap(),
        tuning::quiet(&before, Quiet::default())
    );
    assert_eq!(
        (e.live().quiet, e.live().paused, e.live().games.len()),
        (1, 1, 1)
    );
    // Never the game itself.
    assert_eq!(tuning::level(&game.id()).unwrap().priority, before.priority);
    game.stop();
    let ended = (0..12).any(|_| e.tick(&s));
    assert!(ended && gaming::active().is_none());
    assert_eq!(tuning::level(&loud.id()).unwrap(), before);
    assert_eq!(gaming::unfinished(), 0);
    drop(paused);
}

#[test]
fn two_games_and_the_first_one_ends() {
    let (dir, _turn) = data();
    let (mut one, two) = (
        Program::new(&dir.join("g1"), "one-game.exe"),
        Program::new(&dir.join("g2"), "two-game.exe"),
    );
    let s = settings(&[&one, &two]);
    let mut e = Engine::default();
    assert!(e.foreground(one.0, &s) && e.foreground(two.0, &s));
    let first = gaming::active().unwrap().game.unwrap().id;
    assert!(first.contains("one-game"));
    one.stop();
    assert!((0..12).any(|_| e.tick(&s)));
    let now = gaming::active().unwrap();
    assert!(
        now.game.unwrap().id.contains("two-game"),
        "the boost goes on for the other game"
    );
    ops::restore_everything().unwrap();
    assert!(gaming::active().is_none());
}

#[test]
fn a_game_can_be_left_out_and_a_choice_by_hand_stays() {
    let (dir, _turn) = data();
    let game = Program::new(&dir.join("o"), "off-game.exe");
    let mut s = settings(&[&game]);
    let id = trust_core::library::games(&s.booster.manual)
        .into_iter()
        .find(|g| g.name == "Test game")
        .unwrap()
        .id;
    s.booster.games.insert(
        id.clone(),
        trust_core::settings::GameSettings {
            off: true,
            ..Default::default()
        },
    );
    let mut e = Engine::default();
    assert!(e.foreground(game.0, &s) && gaming::active().is_none());
    s.booster.games.clear();
    gaming::activate(
        Profile::Gaming,
        &Boost {
            preset: Preset::Custom,
            options: nothing_else(),
            ..Default::default()
        },
        false,
    )
    .unwrap();
    let mut e = Engine::default();
    e.foreground(game.0, &s);
    assert!(!gaming::active().unwrap().automatic);
    gaming::deactivate().unwrap();
}

/// The part that dies: runs only as a child of the test below.
#[test]
fn child_that_gets_killed() {
    let Ok(pid) = std::env::var("TRUST_TEST_VICTIM") else {
        return;
    };
    let process = tuning::identify(pid.parse().unwrap()).unwrap().0;
    let before = tuning::level(&process).unwrap();
    let after = tuning::quiet(&before, Quiet::default());
    gaming::activate(
        Profile::Gaming,
        &Boost {
            options: nothing_else(),
            ..Default::default()
        },
        // Started by hand: a boost ends with the app all the same.
        false,
    )
    .unwrap();
    assert!(
        gaming::add(Change::Level {
            process: process.clone(),
            before,
            after
        })
        .unwrap()
    );
    assert!(gaming::add(Change::Suspended { process }).unwrap());
    std::fs::write(util::data_dir().join("ready"), "").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(60));
}

#[test]
fn a_killed_app_leaves_nothing_behind() {
    let (dir, _turn) = data();
    let victim = Program::new(&dir.join("v"), "victim.exe");
    let before = tuning::level(&victim.id()).unwrap();
    let mut app = Command::new(std::env::current_exe().unwrap())
        .args(["child_that_gets_killed", "--exact"])
        .env("TRUST_TEST_VICTIM", victim.0.to_string())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let ready = dir.join("ready");
    for _ in 0..100 {
        if ready.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(ready.exists());
    assert_ne!(tuning::level(&victim.id()).unwrap(), before);
    // While that app lives, another copy keeps its hands off.
    gaming::app_ended().unwrap();
    assert_ne!(tuning::level(&victim.id()).unwrap(), before);
    app.kill().unwrap();
    app.wait().unwrap();
    // What the watchdog and the next start call.
    gaming::app_ended().unwrap();
    assert_eq!(tuning::level(&victim.id()).unwrap(), before);
    assert!(gaming::active().is_none() && gaming::unfinished() == 0);
}

#[test]
fn a_comparison_needs_a_game_and_a_counter() {
    let (dir, _turn) = data();
    let game = Program::new(&dir.join("n"), "bench-game.exe");
    let s = settings(&[&game]);
    let mut e = Engine::default();
    assert!(e.start_bench("x", 3, 60).is_err());
    e.foreground(game.0, &s);
    e.tick(&s);
    let id = e.live().games[0].game.id.clone();
    assert!(matches!(
        e.start_bench(&id, 3, 60),
        Err(trust_core::Error::NeedsAdmin)
    ));
    ops::restore_everything().unwrap();
}
