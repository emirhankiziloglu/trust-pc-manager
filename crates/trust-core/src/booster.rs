//! The part that runs while a game runs: notices games, keeps the background quiet, measures, and puts everything
//! back. Without a game it does nothing at all; it is woken by the window that comes to the front.

use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::background::{Program, Watcher, foreground};
use crate::elevate::{self, Op};
use crate::frames::{Access, Batch, Tracer, access};
use crate::gaming::{self, GameRef, GamingState, Profile};
use crate::hud::Hud;
use crate::library::{self, Game, Source};
use crate::sensors::{Reading, Sensors};
use crate::sessions::{Archive, BenchRef, Now, Recorder};
use crate::settings::Settings;
use crate::tuning::{self, ProcessId};
use crate::util::{Ctx, Progress, now_ms};
use crate::{Error, Result, display, ops};

/// Sessions shorter than this say nothing.
const LEAST_SECONDS: f32 = 30.0;
/// Time for things to settle after switching the boost on or off, in seconds.
const SETTLE: u32 = 10;
/// Seconds a game may be gone before it counts as ended: many are started by a launcher that then quits.
const GRACE: u8 = 5;

/// Where frame events come from.
pub enum Feed {
    Own(Tracer),
    Helper(Helper),
}

/// The elevated helper, counting until this is dropped.
pub struct Helper {
    cancel: Arc<AtomicBool>,
    batch: Arc<Mutex<Batch>>,
    alive: Arc<AtomicBool>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Helper {
    /// Shows one Windows prompt and returns once the helper counts.
    pub fn start() -> Result<Self> {
        let me = Self {
            cancel: Arc::default(),
            batch: Arc::default(),
            alive: Arc::new(AtomicBool::new(true)),
        };
        let (batch, alive, cancel) = (me.batch.clone(), me.alive.clone(), me.cancel.clone());
        let (first, started) = std::sync::mpsc::channel();
        let ready = first.clone();
        std::thread::spawn(move || {
            let ctx = Ctx::new(cancel, move |p: Progress| {
                let Some(new) = p.frames else { return };
                let mut b = batch.lock().unwrap();
                // Nobody collects while no game runs.
                if b.frames.len() > 200_000 || b.net.len() > 20_000 {
                    *b = Batch::default();
                }
                b.frames.extend(new.frames);
                b.net.extend(new.net);
                b.lost = new.lost;
                let _ = ready.send(Ok(()));
            });
            let r = elevate::run(&Op::Trace { network: true }, &ctx);
            alive.store(false, Ordering::Relaxed);
            let _ = first.send(r.map(|_| ()));
        });
        started
            .recv()
            .map_err(|_| Error::Command("helper".into()))??;
        Ok(me)
    }
}

impl Feed {
    fn take(&self) -> Batch {
        match self {
            Feed::Own(t) => t.take(),
            Feed::Helper(h) => {
                let mut b = h.batch.lock().unwrap();
                let lost = b.lost;
                std::mem::replace(
                    &mut *b,
                    Batch {
                        lost,
                        ..Default::default()
                    },
                )
            }
        }
    }
    fn alive(&self) -> bool {
        match self {
            Feed::Own(_) => true,
            Feed::Helper(h) => h.alive.load(Ordering::Relaxed),
        }
    }
}

struct Running {
    game: Game,
    process: ProcessId,
    since: u64,
    pids: Vec<u32>,
    recorder: Option<Recorder>,
    gone: u8,
}

impl Running {
    fn reference(&self) -> GameRef {
        GameRef {
            id: self.game.id.clone(),
            name: self.game.name.clone(),
        }
    }
}

struct Bench {
    id: String,
    game: String,
    runs: u32,
    seconds: u32,
    /// Off, on, off, on: drift of the PC hits both sides alike.
    phase: u32,
    /// Seconds of this phase so far, settling included.
    at: u32,
    recorder: Option<Recorder>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BenchNow {
    pub id: String,
    pub run: u32,
    pub runs: u32,
    pub boosted: bool,
    /// Waits until the game is in front.
    pub waiting: bool,
    pub settling: bool,
    /// Seconds until the whole comparison is done.
    pub left: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Counting {
    Off,
    On,
    /// Through the helper with administrator rights.
    Helper,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunningGame {
    #[serde(flatten)]
    pub game: GameRef,
    pub since: u64,
}

/// What the UI shows once a second.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Live {
    pub games: Vec<RunningGame>,
    pub counting: Counting,
    pub now: Now,
    pub reading: Option<Reading>,
    pub others_cpu: Option<f32>,
    pub quiet: usize,
    pub paused: usize,
    /// Bytes per second: the game, everything else. Only while counting.
    pub net_game: Option<(u64, u64)>,
    pub net_others: Option<(u64, u64)>,
    pub bench: Option<BenchNow>,
    pub bench_error: Option<String>,
}

pub struct Engine {
    library: Vec<Game>,
    read: Instant,
    running: Vec<Running>,
    feed: Option<Feed>,
    sensors: Option<Sensors>,
    watcher: Option<Watcher>,
    hud: Option<Hud>,
    bench: Option<Bench>,
    bench_error: Option<String>,
    /// The UI shows live numbers, so they are wanted without a game as well.
    pub watched: bool,
    state: Option<GamingState>,
    seconds: u64,
    last: Instant,
    live: Live,
}

impl Default for Engine {
    fn default() -> Self {
        let live = Live {
            games: vec![],
            counting: Counting::Off,
            now: Now::default(),
            reading: None,
            others_cpu: None,
            quiet: 0,
            paused: 0,
            net_game: None,
            net_others: None,
            bench: None,
            bench_error: None,
        };
        Self {
            library: vec![],
            read: Instant::now() - Duration::from_secs(3600),
            running: vec![],
            feed: None,
            sensors: None,
            watcher: None,
            hud: None,
            bench: None,
            bench_error: None,
            watched: false,
            state: gaming::active(),
            seconds: 0,
            last: Instant::now(),
            live,
        }
    }
}

fn wanted(s: &Settings) -> bool {
    s.automation.game_detect || s.booster.measure
}

impl Engine {
    /// Whether `tick` has to be called every second.
    pub fn busy(&self) -> bool {
        self.watched
            || !self.running.is_empty()
            || self
                .state
                .as_ref()
                .is_some_and(|s| s.profile == Profile::Gaming)
    }

    pub fn live(&self) -> &Live {
        &self.live
    }

    /// Something outside changed the profile or the settings.
    pub fn refresh(&mut self) {
        self.state = gaming::active();
        self.read = Instant::now() - Duration::from_secs(3600);
    }

    pub fn use_helper(&mut self, h: Option<Helper>) {
        self.feed = h.map(Feed::Helper);
    }

    /// Games that ran before the app did.
    pub fn look_around(&mut self, s: &Settings) {
        if !wanted(s) {
            return;
        }
        self.library(s);
        let dirs: Vec<PathBuf> = self.library.iter().map(|g| g.dir.clone()).collect();
        for (pid, _) in Watcher::default().below(&dirs) {
            self.foreground(pid, s);
        }
        if let Some(pid) = foreground() {
            self.foreground(pid, s);
        }
    }

    fn library(&mut self, s: &Settings) {
        // Reading it takes a few milliseconds, but not at every change of windows.
        if self.read.elapsed() > Duration::from_secs(300) {
            self.library = library::games(&s.booster.manual);
            self.read = Instant::now();
        }
    }

    fn find(&self, exe: &std::path::Path, name: &str, s: &Settings) -> Option<Game> {
        library::find(&self.library, exe).cloned().or_else(|| {
            s.automation
                .games
                .iter()
                .any(|g| g.eq_ignore_ascii_case(name))
                .then(|| Game {
                    id: format!("exe:{}", name.to_lowercase()),
                    name: exe
                        .file_stem()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| name.into()),
                    source: Source::Manual,
                    dir: exe.parent().unwrap_or(exe).into(),
                    exe: Some(exe.into()),
                })
        })
    }

    /// Another window came to the front. Returns whether a game started.
    pub fn foreground(&mut self, pid: u32, s: &Settings) -> bool {
        if !wanted(s) || self.running.iter().any(|r| r.pids.contains(&pid)) {
            return false;
        }
        let Ok((process, exe)) = tuning::identify(pid) else {
            return false;
        };
        self.library(s);
        let Some(game) = self.find(&exe, &process.name, s) else {
            return false;
        };
        if let Some(r) = self.running.iter_mut().find(|r| r.game.id == game.id) {
            r.pids.push(pid);
            return false;
        }
        let mut r = Running {
            game,
            process,
            since: now_ms(),
            pids: vec![pid],
            recorder: None,
            gone: 0,
        };
        let boost = s
            .boost(Some(r.reference()))
            .filter(|_| s.automation.game_detect);
        self.state = gaming::active();
        // A profile the user chose, or that of a game that already runs, stays.
        let free = self
            .state
            .as_ref()
            .is_none_or(|a| a.automatic && a.profile != Profile::Gaming);
        if let Some(b) = boost.filter(|_| free) {
            let _ = ops::set_boost(Profile::Gaming, &b, true);
            self.state = gaming::active();
        }
        if s.booster.measure {
            r.recorder = Some(Recorder::new(r.reference(), self.preset()));
        }
        self.running.push(r);
        true
    }

    fn preset(&self) -> Option<gaming::Preset> {
        self.state
            .as_ref()
            .filter(|a| a.profile == Profile::Gaming)
            .map(|a| a.preset)
    }

    fn feed_ready(&mut self, s: &Settings) {
        if self.feed.as_ref().is_some_and(|f| !f.alive()) {
            self.feed = None;
        }
        let needed = s.booster.measure && !self.running.is_empty();
        match self.feed {
            None if needed && access() == Access::Ready => {
                self.feed = Tracer::start(true).ok().map(Feed::Own)
            }
            Some(Feed::Own(_)) if !needed => self.feed = None,
            _ => {}
        }
    }

    /// About once a second while [`busy`](Self::busy). Returns whether games came or went.
    pub fn tick(&mut self, s: &Settings) -> bool {
        self.seconds += 1;
        let took = self.last.elapsed().as_secs_f32().clamp(0.2, 10.0);
        self.last = Instant::now();
        if !self.busy() {
            (self.sensors, self.watcher, self.hud, self.live.reading) = (None, None, None, None);
            if matches!(self.feed, Some(Feed::Own(_))) {
                self.feed = None;
            }
            self.live = Live {
                games: vec![],
                now: Now::default(),
                quiet: 0,
                paused: 0,
                net_game: None,
                net_others: None,
                ..self.live.clone()
            };
            return false;
        }
        self.feed_ready(s);
        let batch = self.feed.as_ref().map(|f| f.take());
        // Numbers that nobody sees or keeps are not worth a millisecond of the game's time.
        let used = self.watched || self.feed.is_some() || self.hud.is_some() || s.booster.overlay;
        let boosted = self
            .state
            .as_ref()
            .is_some_and(|a| a.profile == Profile::Gaming);
        let lost = || self.running.iter().any(|r| !tuning::is_alive(&r.process));
        if self.watcher.is_none() || self.seconds.is_multiple_of(3) && (used || boosted || lost()) {
            self.background(s);
        }
        let pids: Vec<u32> = self.running.iter().flat_map(|r| r.pids.clone()).collect();
        if self.sensors.is_none() || used && self.seconds.is_multiple_of(2) {
            let reading = self
                .sensors
                .get_or_insert_with(Sensors::default)
                .read(&pids);
            self.live.reading = Some(reading);
        }
        let reading = self.live.reading.clone().unwrap_or_default();
        let front = foreground();
        self.live.now = Now::default();
        if let Some(b) = &batch {
            for r in &mut self.running {
                // Without a recorder the numbers are still shown, just not kept.
                let rec = r.recorder.get_or_insert_with(|| {
                    Recorder::new(
                        GameRef {
                            id: r.game.id.clone(),
                            name: r.game.name.clone(),
                        },
                        None,
                    )
                });
                let now = rec.second(b, &r.pids, &reading, self.live.others_cpu);
                if front.is_some_and(|f| r.pids.contains(&f)) || self.live.now.fps.is_none() {
                    self.live.now = now;
                }
            }
            let sum = |own: bool| {
                let (d, u) = b
                    .net
                    .iter()
                    .filter(|n| pids.contains(&n.0) == own)
                    .fold((0, 0), |a, n| (a.0 + n.1, a.1 + n.2));
                ((d as f32 / took) as u64, (u as f32 / took) as u64)
            };
            (self.live.net_game, self.live.net_others) = (Some(sum(true)), Some(sum(false)));
        }
        self.bench_second(batch.as_ref(), &reading, front, s);
        let changed = self.ended(s);
        self.overlay(front, s);
        self.live.counting = match self.feed {
            None => Counting::Off,
            Some(Feed::Own(_)) => Counting::On,
            Some(Feed::Helper(_)) => Counting::Helper,
        };
        self.live.games = self
            .running
            .iter()
            .map(|r| RunningGame {
                game: r.reference(),
                since: r.since,
            })
            .collect();
        changed
    }

    fn background(&mut self, s: &Settings) {
        self.state = gaming::active();
        let mains: Vec<u32> = self.running.iter().map(|r| r.process.pid).collect();
        let w = self.watcher.get_or_insert_with(Watcher::default);
        match self.state.as_ref().filter(|a| a.profile == Profile::Gaming) {
            // Without a running game there is nobody to make room for.
            Some(a) if !mains.is_empty() => {
                let options = s
                    .boost(a.game.clone())
                    .map_or_else(|| a.preset.options(&s.gaming), |b| b.options);
                w.act(
                    &mains,
                    &options,
                    &s.booster.keep,
                    &s.booster.always,
                    &a.changes,
                );
                self.state = gaming::active();
            }
            _ => w.look(),
        }
        for r in &mut self.running {
            let own = w.below(std::slice::from_ref(&r.game.dir));
            r.pids = own
                .into_iter()
                .filter(|(_, p)| {
                    library::find(std::slice::from_ref(&r.game), p).is_some()
                        || r.game.exe.as_ref() == Some(p)
                })
                .map(|p| p.0)
                .collect();
            if tuning::is_alive(&r.process) && !r.pids.contains(&r.process.pid) {
                r.pids.push(r.process.pid);
            }
        }
        self.live.others_cpu = Some(w.others_cpu(&mains));
        let changes = self.state.iter().flat_map(|a| &a.changes);
        self.live.quiet = changes
            .clone()
            .filter(|c| matches!(c, crate::changes::Change::Level { .. }))
            .count();
        self.live.paused = changes
            .filter(|c| matches!(c, crate::changes::Change::Suspended { .. }))
            .count();
    }

    /// Finds games that are gone, keeps their sessions and ends or hands over the boost.
    fn ended(&mut self, s: &Settings) -> bool {
        for r in &mut self.running {
            if tuning::is_alive(&r.process) {
                r.gone = 0;
            } else if let Some(p) = r
                .pids
                .iter()
                .find_map(|p| tuning::identify(*p).ok())
                .filter(|(_, e)| library::find(std::slice::from_ref(&r.game), e).is_some())
            {
                // The launcher quit, the game goes on.
                r.process = p.0;
            } else {
                r.gone += 1;
            }
        }
        let (over, on): (Vec<_>, Vec<_>) = std::mem::take(&mut self.running)
            .into_iter()
            .partition(|r| r.gone >= GRACE);
        self.running = on;
        if over.is_empty() {
            return false;
        }
        for r in over {
            self.keep(r, s);
        }
        self.hand_over(s);
        // Administrator rights only last as long as the game they were asked for.
        if self.running.is_empty() && matches!(self.feed, Some(Feed::Helper(_))) {
            self.feed = None;
        }
        true
    }

    fn keep(&mut self, r: Running, s: &Settings) {
        if self.bench.as_ref().is_some_and(|b| b.game == r.game.id) {
            self.bench = None;
            self.bench_error = Some("game_ended".into());
        }
        if let Some(d) = r
            .recorder
            .filter(|_| s.booster.measure)
            .and_then(|rec| rec.finish(refresh_rate(), None, LEAST_SECONDS))
        {
            let _ = Archive::default().add(&d);
        }
    }

    fn hand_over(&mut self, s: &Settings) {
        let Some(a) = gaming::active().filter(|a| a.automatic && a.profile == Profile::Gaming)
        else {
            return;
        };
        if a.game
            .as_ref()
            .is_some_and(|g| self.running.iter().any(|r| r.game.id == g.id))
        {
            return;
        }
        match self
            .running
            .iter()
            .find_map(|r| s.boost(Some(r.reference())))
        {
            Some(b) => drop(ops::set_boost(Profile::Gaming, &b, true)),
            None => drop(ops::set_profile(Profile::Balanced, s, true)),
        }
        self.state = gaming::active();
    }

    fn overlay(&mut self, front: Option<u32>, s: &Settings) {
        let playing = front.is_some_and(|f| self.running.iter().any(|r| r.pids.contains(&f)));
        if !s.booster.overlay || self.running.is_empty() {
            self.hud = None;
            return;
        }
        let mut parts = vec![];
        if playing {
            parts.extend(self.live.now.fps.map(|v| format!("{v:.0} FPS")));
            parts.extend(self.live.now.low1.map(|v| format!("1% {v:.0}")));
            if let Some(r) = &self.live.reading {
                parts.extend(r.gpu.map(|v| format!("GPU {v:.0}%")));
                parts.extend(r.gpu_temp.map(|v| format!("{v:.0}°C")));
                parts.extend(r.cpu.map(|v| format!("CPU {v:.0}%")));
            }
        }
        if self.hud.is_none() {
            self.hud = Hud::new().ok();
        }
        if let Some(h) = &mut self.hud {
            h.show(&parts.join("   "));
        }
    }

    // ---- comparison with and without boost ----

    pub fn start_bench(&mut self, game: &str, runs: u32, seconds: u32) -> Result<()> {
        if !self.running.iter().any(|r| r.game.id == game) {
            return Err(Error::NotFound(game.into()));
        }
        if self.feed.is_none() {
            return Err(Error::NeedsAdmin);
        }
        self.bench_error = None;
        let (runs, seconds) = (runs.clamp(1, 10), seconds.clamp(20, 600));
        self.bench = Some(Bench {
            id: format!("{:x}", now_ms()),
            game: game.into(),
            runs,
            seconds,
            phase: 0,
            at: 0,
            recorder: None,
        });
        Ok(())
    }

    pub fn stop_bench(&mut self, s: &Settings) {
        if self.bench.take().is_some() {
            self.after_bench(s);
        }
        self.live.bench = None;
    }

    /// Back to what this game gets without a comparison.
    fn after_bench(&mut self, s: &Settings) {
        let _ = gaming::deactivate();
        if s.automation.game_detect
            && let Some(b) = self
                .running
                .iter()
                .find_map(|r| s.boost(Some(r.reference())))
        {
            let _ = gaming::activate(Profile::Gaming, &b, true);
        }
        self.state = gaming::active();
    }

    fn bench_second(
        &mut self,
        batch: Option<&Batch>,
        reading: &Reading,
        front: Option<u32>,
        s: &Settings,
    ) {
        self.live.bench_error = self.bench_error.clone();
        self.live.bench = None;
        let Some(mut b) = self.bench.take() else {
            return;
        };
        let Some(r) = self.running.iter().find(|r| r.game.id == b.game) else {
            return;
        };
        let (reference, pids) = (r.reference(), r.pids.clone());
        let boosted = b.phase % 2 == 1;
        let waiting = !front.is_some_and(|f| pids.contains(&f)) || batch.is_none();
        if waiting {
            // Half a run in another window is worth nothing: this phase starts again.
            (b.at, b.recorder) = (0, None);
        } else {
            if b.at == 0 {
                let r = if boosted {
                    let mut boost = s.boost(Some(reference.clone())).unwrap_or_default();
                    // Switched off for this game, but the user asked what it would do.
                    boost.game = Some(reference.clone());
                    gaming::activate(Profile::Gaming, &boost, true).map(|_| ())
                } else {
                    gaming::deactivate().map(|_| ()).or_else(|e| {
                        if matches!(e, Error::NotFound(_)) {
                            Ok(())
                        } else {
                            Err(e)
                        }
                    })
                };
                self.state = gaming::active();
                if let Err(e) = r {
                    self.bench_error = Some(e.to_string());
                    return self.after_bench(s);
                }
            }
            b.at += 1;
            if b.at > SETTLE
                && let Some(batch) = batch
            {
                let preset = self.preset();
                b.recorder
                    .get_or_insert_with(|| Recorder::new(reference, preset))
                    .second(batch, &pids, reading, self.live.others_cpu);
            }
            if b.at >= SETTLE + b.seconds {
                let reference = BenchRef {
                    id: b.id.clone(),
                    boosted,
                };
                match b
                    .recorder
                    .take()
                    .and_then(|r| r.finish(refresh_rate(), Some(reference), b.seconds as f32 * 0.5))
                {
                    Some(d) => drop(Archive::default().add(&d)),
                    None => {
                        self.bench_error = Some("no_frames".into());
                        return self.after_bench(s);
                    }
                }
                (b.phase, b.at) = (b.phase + 1, 0);
            }
        }
        if b.phase >= b.runs * 2 {
            return self.after_bench(s);
        }
        let one = SETTLE + b.seconds;
        self.live.bench = Some(BenchNow {
            id: b.id.clone(),
            run: b.phase / 2 + 1,
            runs: b.runs,
            boosted: b.phase % 2 == 1,
            waiting,
            settling: b.at <= SETTLE,
            left: (b.runs * 2 - b.phase) * one - b.at,
        });
        self.bench = Some(b);
    }

    /// The app closes: keep what was measured. Changes are put back by [`gaming::app_ended`].
    pub fn quit(&mut self, s: &Settings) {
        self.hud = None;
        for r in std::mem::take(&mut self.running) {
            self.keep(r, s);
        }
        self.feed = None;
    }

    pub fn programs(&mut self, s: &Settings) -> Vec<Program> {
        let mains: Vec<u32> = self.running.iter().map(|r| r.process.pid).collect();
        if self.watcher.is_none() {
            // Usage is a difference between two looks.
            let mut w = Watcher::default();
            std::thread::sleep(Duration::from_millis(400));
            w.look();
            self.watcher = Some(w);
        }
        if let Some(w) = &mut self.watcher {
            w.look_if_old();
        }
        let changes = gaming::active().map(|a| a.changes).unwrap_or_default();
        self.watcher
            .as_ref()
            .map(|w| w.programs(&mains, &s.booster.keep, &changes))
            .unwrap_or_default()
    }
}

fn refresh_rate() -> Option<u32> {
    display::primary()
        .and_then(|p| display::mode(&p))
        .map(|m| m.hz)
}

type OnFront = Box<dyn Fn(u32) + Send + Sync>;
static ON_FRONT: OnceLock<OnFront> = OnceLock::new();

/// Calls `f` with the process each time another window comes to the front. Blocks this thread for good; it sleeps
/// until Windows has something to say.
pub fn watch_foreground(f: impl Fn(u32) + Send + Sync + 'static) {
    unsafe extern "system" fn hook(
        _: HWINEVENTHOOK,
        _: u32,
        window: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        if let Some(f) = ON_FRONT.get().filter(|_| pid != 0) {
            f(pid);
        }
    }
    if ON_FRONT.set(Box::new(f)).is_err() {
        return;
    }
    unsafe {
        let h = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(hook),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        let _ = UnhookWinEvent(h);
    }
}
