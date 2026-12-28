//! From frame times to numbers a person can compare, and the history of them.
//!
//! Terms, as shown in the app: "average" is frames divided by time; "1 % low" is the average over the slowest 1 % of
//! the frames (the way CapFrameX calls "1 % low average"); P95 and P99 are frame times that 95 % and 99 % of the
//! frames stay under; a stutter is a frame that takes more than 2.5 times as long as the frames around it.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

use crate::changes::{Record, Store};
use crate::frames::{Batch, Frame};
use crate::gaming::{GameRef, Preset};
use crate::sensors::{Limit, Reading};
use crate::util::{data_dir, now_ms, write_atomic};
use crate::{Error, Result};

/// A pause longer than this is a loading screen or a hidden window, not a slow frame.
const GAP_MS: f32 = 1000.0;
/// Nine hours at 240 FPS. After that a session keeps its numbers and stops growing.
const MAX_FRAMES: usize = 8_000_000;
const MAX_POINTS: usize = 1200;
const MAX_SESSIONS: usize = 300;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub frames: u64,
    pub seconds: f32,
    pub avg_fps: f32,
    /// `None` when there are too few frames for it to mean anything.
    pub low1: Option<f32>,
    pub low01: Option<f32>,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub worst_ms: f32,
    pub stutters: u32,
    /// Share of the time spent in stutters, in percent.
    pub stutter_time: f32,
}

/// `times`: milliseconds per frame, in order. `None` without frames.
pub fn stats(times: &[f32]) -> Option<Stats> {
    let total: f64 = times.iter().map(|t| *t as f64).sum();
    if times.is_empty() || total <= 0.0 {
        return None;
    }
    let mut sorted = times.to_vec();
    sorted.sort_unstable_by(f32::total_cmp);
    let n = sorted.len();
    let quantile = |q: f64| sorted[((n as f64 * q).ceil() as usize).clamp(1, n) - 1];
    let low = |share: f64, least: usize| {
        let slow = &sorted[n - ((n as f64 * share).ceil() as usize).max(1)..];
        (n >= least).then(|| {
            (1000.0 * slow.len() as f64 / slow.iter().map(|t| *t as f64).sum::<f64>()) as f32
        })
    };
    let (mut stutters, mut lost) = (0, 0.0f64);
    // Running average over about 20 frames; a stutter does not raise it, so the next one still counts.
    let mut usual = quantile(0.5);
    for t in times {
        if *t > usual * 2.5 {
            stutters += 1;
            lost += *t as f64;
        } else {
            usual += (*t - usual) / 20.0;
        }
    }
    Some(Stats {
        frames: n as u64,
        seconds: (total / 1000.0) as f32,
        avg_fps: (n as f64 * 1000.0 / total) as f32,
        low1: low(0.01, 100),
        low01: low(0.001, 1000),
        p95_ms: quantile(0.95),
        p99_ms: quantile(0.99),
        worst_ms: sorted[n - 1],
        stutters,
        stutter_time: (100.0 * lost / total) as f32,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// Counted where the game calls Direct3D.
    Direct3d,
    /// Counted in the graphics kernel: Vulkan and OpenGL.
    Kernel,
    /// A recording of another program.
    Imported,
}

/// One second, or more in a long session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub at: f32,
    pub fps: Option<f32>,
    pub worst_ms: Option<f32>,
    pub cpu: Option<f32>,
    pub gpu: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub vram: Option<f32>,
}

/// Averages over a session; shares are percent of the readings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Around {
    pub cpu: Option<f32>,
    pub cpu_core: Option<f32>,
    pub gpu: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub mem: Option<f32>,
    pub vram: Option<f32>,
    pub others_cpu: Option<f32>,
    pub cpu_held_back: Option<f32>,
    pub gpu_heat: Option<f32>,
}

/// One phase of a comparison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BenchRef {
    pub id: String,
    pub boosted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub game: GameRef,
    pub start: u64,
    /// The boost that was active, if any.
    pub preset: Option<Preset>,
    pub method: Method,
    /// Frames handed to Windows.
    pub stats: Stats,
    /// Frames that reached the screen. Only in imported recordings.
    #[serde(default)]
    pub displayed: Option<Stats>,
    pub around: Around,
    pub refresh: Option<u32>,
    #[serde(default)]
    pub bench: Option<BenchRef>,
    /// Windows dropped events, so single frame times may be wrong.
    #[serde(default)]
    pub incomplete: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Details {
    pub session: Session,
    pub points: Vec<Point>,
}

/// Adds up values that are sometimes missing.
#[derive(Default)]
struct Mean(f64, u32);
impl Mean {
    fn add(&mut self, v: Option<f32>) {
        if let Some(v) = v {
            self.0 += v as f64;
            self.1 += 1;
        }
    }
    fn get(&self) -> Option<f32> {
        (self.1 > 0).then_some((self.0 / self.1 as f64) as f32)
    }
}

/// Follows one game.
pub struct Recorder {
    game: GameRef,
    start: u64,
    pub preset: Option<Preset>,
    last: HashMap<(u32, u64), u64>,
    /// The swap chain that shows the game: launchers and overlays can have their own.
    main: Option<(u32, u64)>,
    times: Vec<f32>,
    /// Frame times of the last seconds, for the live numbers.
    recent: std::collections::VecDeque<Vec<f32>>,
    points: Vec<Point>,
    every: f32,
    seconds: u32,
    lost: Option<u32>,
    incomplete: bool,
    means: [Mean; 9],
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Now {
    pub fps: Option<f32>,
    /// Over the last 30 seconds.
    pub low1: Option<f32>,
    pub times: Vec<f32>,
    pub kernel: bool,
}

const LIVE_SECONDS: usize = 30;

impl Recorder {
    pub fn new(game: GameRef, preset: Option<Preset>) -> Self {
        Self {
            game,
            start: now_ms(),
            preset,
            last: HashMap::new(),
            main: None,
            times: vec![],
            recent: Default::default(),
            points: vec![],
            every: 1.0,
            seconds: 0,
            lost: None,
            incomplete: false,
            means: Default::default(),
        }
    }

    /// Everything of about one second. `pids`: the processes of the game.
    pub fn second(
        &mut self,
        batch: &Batch,
        pids: &[u32],
        r: &Reading,
        others_cpu: Option<f32>,
    ) -> Now {
        let mut chains: HashMap<(u32, u64), Vec<Frame>> = HashMap::new();
        for f in batch.frames.iter().filter(|f| pids.contains(&f.pid)) {
            chains.entry((f.pid, f.chain)).or_default().push(*f);
        }
        // The kernel sees Direct3D frames as well, so its count only matters when nobody else counted.
        if chains.keys().any(|k| k.1 != 0) {
            chains.retain(|k, _| k.1 != 0);
        }
        if let Some((best, frames)) = chains.iter().max_by_key(|(_, f)| f.len())
            && self
                .main
                .and_then(|m| chains.get(&m))
                .is_none_or(|m| m.len() * 2 < frames.len())
        {
            self.main = Some(*best);
        }
        let mut times = vec![];
        for (key, frames) in &mut chains {
            frames.sort_unstable_by_key(|f| f.at);
            for f in frames {
                let before = self.last.insert(*key, f.at);
                if Some(*key) == self.main
                    && let Some(ms) = before
                        .and_then(|b| f.at.checked_sub(b))
                        .map(|us| us as f32 / 1000.0)
                    && ms > 0.0
                    && ms < GAP_MS
                {
                    times.push(ms);
                }
            }
        }
        self.incomplete |= self
            .lost
            .replace(batch.lost)
            .is_some_and(|l| batch.lost > l);
        let live = stats(&times);
        if self.times.len() + times.len() <= MAX_FRAMES {
            self.times.extend(&times);
        }
        let share = |used: Option<u64>, total: u64| {
            used.filter(|_| total > 0)
                .map(|u| (u as f64 * 100.0 / total as f64) as f32)
        };
        let vram = share(r.vram_used, r.vram_total);
        let flag = |b: Option<bool>| b.map(|b| if b { 100.0 } else { 0.0 });
        let values = [
            r.cpu,
            r.cpu_core,
            r.gpu,
            r.gpu_temp,
            share(Some(r.mem_used), r.mem_total),
            vram,
            others_cpu,
            flag(r.cpu_held_back),
            flag(r.gpu.map(|_| r.gpu_limit == Some(Limit::Heat))),
        ];
        self.means
            .iter_mut()
            .zip(values)
            .for_each(|(m, v)| m.add(v));
        self.point(Point {
            at: self.seconds as f32,
            fps: live.as_ref().map(|s| s.avg_fps),
            worst_ms: live.as_ref().map(|s| s.worst_ms),
            cpu: r.cpu,
            gpu: r.gpu,
            gpu_temp: r.gpu_temp,
            vram,
        });
        self.seconds += 1;
        self.recent.push_back(times.clone());
        if self.recent.len() > LIVE_SECONDS {
            self.recent.pop_front();
        }
        let window: Vec<f32> = self.recent.iter().flatten().copied().collect();
        Now {
            fps: live.map(|s| s.avg_fps),
            low1: stats(&window).and_then(|s| s.low1),
            times,
            kernel: self.main.is_some_and(|m| m.1 == 0),
        }
    }

    fn point(&mut self, p: Point) {
        match self.points.last_mut().filter(|l| p.at - l.at < self.every) {
            Some(l) => join(l, &p),
            None => self.points.push(p),
        }
        if self.points.len() > MAX_POINTS {
            self.every *= 2.0;
            self.points = self
                .points
                .chunks(2)
                .map(|c| {
                    let mut a = c[0].clone();
                    if let Some(b) = c.get(1) {
                        join(&mut a, b);
                    }
                    a
                })
                .collect();
        }
    }

    /// `None` when too little was recorded to say anything.
    pub fn finish(
        self,
        refresh: Option<u32>,
        bench: Option<BenchRef>,
        least_seconds: f32,
    ) -> Option<Details> {
        let stats = stats(&self.times).filter(|s| s.seconds >= least_seconds)?;
        let [
            cpu,
            cpu_core,
            gpu,
            gpu_temp,
            mem,
            vram,
            others_cpu,
            cpu_held_back,
            gpu_heat,
        ] = self.means.map(|m| m.get());
        let session = Session {
            id: format!("{:x}-{:x}", self.start, std::process::id()),
            game: self.game,
            start: self.start,
            preset: self.preset,
            method: if self.main.is_some_and(|m| m.1 == 0) {
                Method::Kernel
            } else {
                Method::Direct3d
            },
            stats,
            displayed: None,
            around: Around {
                cpu,
                cpu_core,
                gpu,
                gpu_temp,
                mem,
                vram,
                others_cpu,
                cpu_held_back,
                gpu_heat,
            },
            refresh,
            bench,
            incomplete: self.incomplete,
        };
        Some(Details {
            session,
            points: self.points,
        })
    }
}

/// Two neighbouring points become one: averages, but the worst frame stays the worst.
fn join(a: &mut Point, b: &Point) {
    fn mean(a: &mut Option<f32>, b: Option<f32>) {
        *a = match (*a, b) {
            (Some(x), Some(y)) => Some((x + y) / 2.0),
            (x, y) => x.or(y),
        };
    }
    mean(&mut a.fps, b.fps);
    mean(&mut a.cpu, b.cpu);
    mean(&mut a.gpu, b.gpu);
    mean(&mut a.gpu_temp, b.gpu_temp);
    mean(&mut a.vram, b.vram);
    a.worst_ms = a.worst_ms.into_iter().chain(b.worst_ms).reduce(f32::max);
}

// ---- comparison ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Better,
    Worse,
    /// The difference is no bigger than that between two equal runs.
    NoDifference,
    /// Fewer than two runs on a side: there is no way to know how much runs differ by chance.
    TooFewRuns,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Difference {
    pub metric: &'static str,
    pub before: f32,
    pub after: f32,
    /// Percent, positive when the number went up.
    pub change: f32,
    /// How far runs of the same kind lie apart, in percent of `before`.
    pub spread: f32,
    pub verdict: Verdict,
}

/// A difference counts only when no run of one side reaches into the range of the other, and it is 2 % or more.
fn judge(
    metric: &'static str,
    more_is_better: bool,
    before: &[f32],
    after: &[f32],
) -> Option<Difference> {
    let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len() as f32;
    let range = |v: &[f32]| {
        (
            v.iter().copied().fold(f32::MAX, f32::min),
            v.iter().copied().fold(f32::MIN, f32::max),
        )
    };
    if before.is_empty() || after.is_empty() || mean(before) <= 0.0 {
        return None;
    }
    let (b, a) = (mean(before), mean(after));
    let ((b0, b1), (a0, a1)) = (range(before), range(after));
    let change = (a - b) * 100.0 / b;
    let verdict = if before.len() < 2 || after.len() < 2 {
        Verdict::TooFewRuns
    } else if change.abs() < 2.0 || !(a0 > b1 || a1 < b0) {
        Verdict::NoDifference
    } else if (change > 0.0) == more_is_better {
        Verdict::Better
    } else {
        Verdict::Worse
    };
    Some(Difference {
        metric,
        before: b,
        after: a,
        change,
        spread: (b1 - b0).max(a1 - a0) * 100.0 / b,
        verdict,
    })
}

pub fn compare(before: &[Session], after: &[Session]) -> Vec<Difference> {
    let side = |s: &[Session], f: fn(&Stats) -> Option<f32>| {
        s.iter().filter_map(|s| f(&s.stats)).collect::<Vec<_>>()
    };
    let one = |name, more, f: fn(&Stats) -> Option<f32>| {
        judge(name, more, &side(before, f), &side(after, f))
    };
    [
        one("avg_fps", true, |s| Some(s.avg_fps)),
        one("low1", true, |s| s.low1),
        one("low01", true, |s| s.low01),
        one("p99_ms", false, |s| Some(s.p99_ms)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// What a whole comparison says. Average and 1 % low decide; getting worse in one weighs more than better in the other.
pub fn overall(d: &[Difference]) -> Verdict {
    let of = |v| {
        d.iter()
            .filter(|d| ["avg_fps", "low1"].contains(&d.metric))
            .any(|d| d.verdict == v)
    };
    [Verdict::TooFewRuns, Verdict::Worse, Verdict::Better]
        .into_iter()
        .find(|v| of(*v))
        .unwrap_or(Verdict::NoDifference)
}

/// Whether the newest session of a game is clearly slower than its earlier ones: below every one of the last three to
/// ten, and at least 5 % below their middle. Returns the loss in percent.
pub fn regression(list: &[Session], game: &str) -> Option<f32> {
    let mut own: Vec<&Session> = list
        .iter()
        .filter(|s| s.game.id == game && s.bench.is_none() && s.method != Method::Imported)
        .collect();
    own.sort_by_key(|s| std::cmp::Reverse(s.start));
    let (last, before) = own.split_first()?;
    let mut fps: Vec<f32> = before.iter().take(10).map(|s| s.stats.avg_fps).collect();
    if fps.len() < 3 {
        return None;
    }
    fps.sort_by(f32::total_cmp);
    let middle = fps[fps.len() / 2];
    let loss = (middle - last.stats.avg_fps) * 100.0 / middle;
    (loss >= 5.0 && last.stats.avg_fps < fps[0]).then_some(loss)
}

// ---- storage ----

#[derive(Default, Serialize, Deserialize)]
struct Index {
    sessions: Vec<Session>,
}
impl Record for Index {
    fn changes(&mut self) -> &mut Vec<crate::changes::Change> {
        unreachable!("sessions change nothing")
    }
    fn since(&self) -> u64 {
        0
    }
}

pub struct Archive {
    dir: PathBuf,
}

impl Default for Archive {
    fn default() -> Self {
        Self {
            dir: data_dir().join("sessions"),
        }
    }
}

impl Archive {
    fn store(&self) -> Store {
        Store {
            dir: self.dir.clone(),
            name: "index",
        }
    }

    fn file(&self, id: &str) -> Result<PathBuf> {
        let ok = !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        if ok {
            Ok(self.dir.join(format!("s{id}.json")))
        } else {
            Err(Error::Invalid(id.into()))
        }
    }

    /// Newest first.
    pub fn list(&self) -> Vec<Session> {
        self.store().load::<Index>().unwrap_or_default().sessions
    }

    fn edit(&self, f: impl FnOnce(&mut Vec<Session>)) -> Result<()> {
        let store = self.store();
        let _lock = store.lock()?;
        let mut i: Index = store.load().unwrap_or_default();
        f(&mut i.sessions);
        i.sessions.sort_by_key(|s| std::cmp::Reverse(s.start));
        for old in i.sessions.drain(MAX_SESSIONS.min(i.sessions.len())..) {
            let _ = std::fs::remove_file(self.file(&old.id)?);
        }
        store.save(&i)
    }

    pub fn add(&self, d: &Details) -> Result<()> {
        write_atomic(&self.file(&d.session.id)?, &serde_json::to_vec(d)?)?;
        self.edit(|all| {
            all.retain(|s| s.id != d.session.id);
            all.push(d.session.clone());
        })
    }

    pub fn get(&self, id: &str) -> Result<Details> {
        let bytes = std::fs::read(self.file(id)?).map_err(|_| Error::NotFound(id.into()))?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn remove(&self, ids: &[String]) -> Result<()> {
        for id in ids {
            let _ = std::fs::remove_file(self.file(id)?);
        }
        self.edit(|all| all.retain(|s| !ids.contains(&s.id)))
    }

    /// Writes sessions to a file the user chose: everything as JSON, or one line per session as CSV.
    pub fn export(&self, ids: &[String], to: &std::path::Path) -> Result<()> {
        let kind = to
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let bytes = match kind.as_str() {
            "json" => {
                let all = ids
                    .iter()
                    .map(|id| self.get(id))
                    .collect::<Result<Vec<_>>>()?;
                serde_json::to_vec_pretty(&all)?
            }
            "csv" => csv(&self
                .list()
                .into_iter()
                .filter(|s| ids.contains(&s.id))
                .collect::<Vec<_>>())
            .into_bytes(),
            _ => return Err(Error::Invalid(to.display().to_string())),
        };
        write_atomic(to, &bytes)
    }
}

pub fn csv(list: &[Session]) -> String {
    let cell = |s: &str| {
        // A name that starts like a formula must stay text in a spreadsheet.
        let safe = if s.starts_with(['=', '+', '-', '@']) {
            format!("'{s}")
        } else {
            s.into()
        };
        format!("\"{}\"", safe.replace('"', "\"\""))
    };
    let opt = |v: Option<f32>| v.map(|v| format!("{v:.2}")).unwrap_or_default();
    let word = |v: serde_json::Result<serde_json::Value>| {
        v.ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default()
    };
    let mut out = String::from(
        "id,game,start_unix_ms,method,preset,comparison,boosted,frames,seconds,avg_fps,low_1pct_fps,low_0_1pct_fps,p95_ms,p99_ms,worst_ms,stutters,stutter_time_pct,displayed_avg_fps,cpu_pct,gpu_pct,gpu_temp_c,mem_pct,vram_pct,other_programs_cpu_pct,incomplete\r\n",
    );
    for s in list {
        let (t, a) = (&s.stats, &s.around);
        let row = [
            s.id.clone(),
            cell(&s.game.name),
            s.start.to_string(),
            word(serde_json::to_value(s.method)),
            s.preset
                .map(|p| word(serde_json::to_value(p)))
                .unwrap_or_default(),
            s.bench.as_ref().map(|b| b.id.clone()).unwrap_or_default(),
            s.bench
                .as_ref()
                .map(|b| b.boosted.to_string())
                .unwrap_or_default(),
            t.frames.to_string(),
            format!("{:.1}", t.seconds),
            format!("{:.2}", t.avg_fps),
            opt(t.low1),
            opt(t.low01),
            format!("{:.3}", t.p95_ms),
            format!("{:.3}", t.p99_ms),
            format!("{:.3}", t.worst_ms),
            t.stutters.to_string(),
            format!("{:.2}", t.stutter_time),
            opt(s.displayed.as_ref().map(|d| d.avg_fps)),
            opt(a.cpu),
            opt(a.gpu),
            opt(a.gpu_temp),
            opt(a.mem),
            opt(a.vram),
            opt(a.others_cpu),
            s.incomplete.to_string(),
        ];
        out += &row.join(",");
        out += "\r\n";
    }
    out
}

/// Reads a recording of PresentMon or CapFrameX (their CSV files). Columns are found by name, so all versions work
/// that have the time between presents. The time between screen changes gives the frames that were really shown.
pub fn import(name: &str, text: &str) -> Result<Details> {
    let bad = || Error::Invalid(name.into());
    // CapFrameX puts comment lines in front.
    let mut lines = text
        .trim_start_matches('\u{feff}')
        .lines()
        .skip_while(|l| l.starts_with("//") || l.trim().is_empty());
    let head: Vec<String> = lines
        .next()
        .ok_or_else(bad)?
        .split(',')
        .map(|c| c.trim().trim_matches('"').to_lowercase())
        .collect();
    let column = |names: &[&str]| names.iter().find_map(|n| head.iter().position(|h| h == n));
    let between = column(&["msbetweenpresents", "frametime"]).ok_or_else(bad)?;
    let shown = column(&["msbetweendisplaychange", "displayedtime"]);
    let (app, chain) = (column(&["application"]), column(&["swapchainaddress"]));
    let mut groups: HashMap<(String, String), (Vec<f32>, Vec<f32>)> = HashMap::new();
    for l in lines {
        let cells: Vec<&str> = l.split(',').collect();
        let text = |i: Option<usize>| {
            i.and_then(|i| cells.get(i))
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        let number = |i: usize| {
            cells
                .get(i)
                .and_then(|s| s.trim().parse::<f32>().ok())
                .filter(|v| *v > 0.0 && *v < GAP_MS)
        };
        let g = groups.entry((text(app), text(chain))).or_default();
        g.0.extend(number(between));
        g.1.extend(shown.and_then(number));
        if g.0.len() > MAX_FRAMES {
            return Err(bad());
        }
    }
    let ((app, _), (times, screen)) = groups
        .into_iter()
        .max_by_key(|g| g.1.0.len())
        .ok_or_else(bad)?;
    let stats_all = stats(&times).ok_or_else(bad)?;
    let (mut points, mut at, mut from) = (vec![], 0.0f32, 0);
    let every = (stats_all.seconds / MAX_POINTS as f32).max(1.0);
    for (i, t) in times.iter().enumerate() {
        at += t / 1000.0;
        if at >= (points.len() + 1) as f32 * every {
            let part = stats(&times[from..=i]);
            points.push(Point {
                at,
                fps: part.as_ref().map(|s| s.avg_fps),
                worst_ms: part.map(|s| s.worst_ms),
                ..Default::default()
            });
            from = i + 1;
        }
    }
    let title = if app.is_empty() {
        name.to_string()
    } else {
        app.trim_end_matches(".exe").to_string()
    };
    let session = Session {
        id: format!(
            "{:x}-{:x}",
            now_ms(),
            blake3::hash(text.as_bytes()).as_bytes()[0]
        ),
        game: GameRef {
            id: format!("import:{}", title.to_lowercase()),
            name: title,
        },
        start: now_ms(),
        preset: None,
        method: Method::Imported,
        stats: stats_all,
        displayed: stats(&screen),
        around: Around::default(),
        refresh: None,
        bench: None,
        incomplete: false,
    };
    Ok(Details { session, points })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn session(game: &str, start: u64, fps: f32) -> Session {
        Session {
            id: format!("{start:x}"),
            game: GameRef {
                id: game.into(),
                name: game.into(),
            },
            start,
            preset: None,
            method: Method::Direct3d,
            stats: Stats {
                frames: 5000,
                seconds: 60.0,
                avg_fps: fps,
                low1: Some(fps * 0.7),
                p99_ms: 1500.0 / fps,
                ..Default::default()
            },
            displayed: None,
            around: Around::default(),
            refresh: Some(144),
            bench: None,
            incomplete: false,
        }
    }

    #[test]
    fn numbers_from_frame_times() {
        // 990 frames of 10 ms and 10 of 40 ms, spread out.
        let t: Vec<f32> = (0..1000)
            .map(|i| if i % 100 == 50 { 40.0 } else { 10.0 })
            .collect();
        let s = stats(&t).unwrap();
        assert!((s.avg_fps - 1000.0 * 1000.0 / 10300.0).abs() < 0.01);
        assert_eq!((s.low1, s.low01), (Some(25.0), Some(25.0)));
        assert_eq!((s.p95_ms, s.p99_ms, s.worst_ms), (10.0, 10.0, 40.0));
        assert_eq!(s.stutters, 10);
        assert!((s.stutter_time - 400.0 / 103.0).abs() < 0.01);
        assert_eq!(stats(&[]), None);
        let few = stats(&[10.0; 50]).unwrap();
        assert_eq!((few.low1, few.low01, few.stutters), (None, None, 0));
    }

    fn batch(pid: u32, chain: u64, from: u64, step: u64, n: u64) -> Vec<Frame> {
        (0..n)
            .map(|i| Frame {
                pid,
                chain,
                at: from + i * step,
            })
            .collect()
    }

    #[test]
    fn the_recorder_follows_the_game_only() {
        let mut r = Recorder::new(
            GameRef {
                id: "g".into(),
                name: "G".into(),
            },
            None,
        );
        let mut last = Now::default();
        for sec in 0..5u64 {
            let t = sec * 1_000_000;
            // Game at 100 FPS, its overlay at 10, the kernel's view of both, and another program.
            let frames = [
                batch(1, 7, t, 10_000, 100),
                batch(1, 8, t, 100_000, 10),
                batch(1, 0, t, 9_000, 110),
                batch(2, 9, t, 1_000, 1000),
            ]
            .concat();
            last = r.second(
                &Batch {
                    frames,
                    net: vec![],
                    lost: 0,
                },
                &[1],
                &Reading::default(),
                Some(3.0),
            );
        }
        assert!((last.fps.unwrap() - 100.0).abs() < 0.1 && !last.kernel);
        let d = r.finish(Some(144), None, 3.0).unwrap();
        assert!((d.session.stats.avg_fps - 100.0).abs() < 0.1);
        assert_eq!(
            (
                d.session.method,
                d.points.len(),
                d.session.around.others_cpu
            ),
            (Method::Direct3d, 5, Some(3.0))
        );
    }

    #[test]
    fn vulkan_is_counted_by_the_kernel_and_pauses_do_not_count() {
        let mut r = Recorder::new(
            GameRef {
                id: "g".into(),
                name: "G".into(),
            },
            None,
        );
        let frames = [
            batch(1, 0, 0, 20_000, 50),
            batch(1, 0, 10_000_000, 20_000, 50),
        ]
        .concat();
        let n = r.second(
            &Batch {
                frames,
                net: vec![],
                lost: 0,
            },
            &[1],
            &Reading::default(),
            None,
        );
        assert!(n.kernel && (n.fps.unwrap() - 50.0).abs() < 0.1);
        assert!(r.finish(None, None, 30.0).is_none());
    }

    #[test]
    fn long_sessions_stay_small() {
        let mut r = Recorder::new(
            GameRef {
                id: "g".into(),
                name: "G".into(),
            },
            None,
        );
        for s in 0..5000 {
            r.point(Point {
                at: s as f32,
                fps: Some(60.0),
                worst_ms: Some(if s == 100 { 99.0 } else { 17.0 }),
                ..Default::default()
            });
        }
        assert!(
            r.points.len() <= MAX_POINTS && r.points.len() > MAX_POINTS / 4,
            "{}",
            r.points.len()
        );
        assert!(r.points.iter().any(|p| p.worst_ms == Some(99.0)));
        assert!(r.points.windows(2).all(|w| w[0].at < w[1].at));
    }

    #[test]
    fn a_difference_has_to_be_bigger_than_chance() {
        let s = |v: &[f32]| {
            v.iter()
                .enumerate()
                .map(|(i, f)| session("g", i as u64, *f))
                .collect::<Vec<_>>()
        };
        let v = |b: &[f32], a: &[f32]| overall(&compare(&s(b), &s(a)));
        assert_eq!(
            v(&[100.0, 101.0, 99.0], &[110.0, 111.0, 109.0]),
            Verdict::Better
        );
        assert_eq!(
            v(&[100.0, 101.0, 99.0], &[90.0, 91.0, 89.0]),
            Verdict::Worse
        );
        assert_eq!(
            v(&[100.0, 120.0, 99.0], &[110.0, 111.0, 109.0]),
            Verdict::NoDifference
        );
        assert_eq!(v(&[100.0, 100.0], &[101.0, 101.0]), Verdict::NoDifference);
        assert_eq!(v(&[100.0], &[150.0]), Verdict::TooFewRuns);
        assert!(compare(&[], &s(&[1.0])).is_empty());
    }

    #[test]
    fn getting_slower_over_time() {
        let mut all: Vec<Session> = [100.0, 104.0, 98.0]
            .iter()
            .enumerate()
            .map(|(i, f)| session("g", i as u64, *f))
            .collect();
        all.push(session("g", 10, 80.0));
        assert!((regression(&all, "g").unwrap() - 20.0).abs() < 0.1);
        all.push(session("g", 11, 97.0));
        assert_eq!(regression(&all, "g"), None);
        assert_eq!(regression(&all, "other"), None);
    }

    #[test]
    fn archive_round_trip_and_export() {
        let t = tempfile::tempdir().unwrap();
        let a = Archive {
            dir: t.path().join("s"),
        };
        assert!(a.list().is_empty());
        for (i, name) in ["=cmd", "B \"x\""].iter().enumerate() {
            a.add(&Details {
                session: session(name, i as u64 + 1, 60.0),
                points: vec![Point::default()],
            })
            .unwrap();
        }
        assert_eq!(a.list().iter().map(|s| s.start).collect::<Vec<_>>(), [2, 1]);
        let ids: Vec<String> = a.list().iter().map(|s| s.id.clone()).collect();
        a.export(&ids, &t.path().join("o.csv")).unwrap();
        a.export(&ids, &t.path().join("o.json")).unwrap();
        assert!(a.export(&ids, &t.path().join("o.exe")).is_err());
        let text = std::fs::read_to_string(t.path().join("o.csv")).unwrap();
        assert!(text.contains("\"'=cmd\"") && text.contains("\"B \"\"x\"\"\""));
        let columns = |l: &str| l.split(',').count();
        assert!(
            text.lines()
                .all(|l| columns(l) == columns(text.lines().next().unwrap()))
        );
        assert_eq!(
            serde_json::from_slice::<Vec<Details>>(
                &std::fs::read(t.path().join("o.json")).unwrap()
            )
            .unwrap()
            .len(),
            2
        );
        assert!(a.get(r"..\x").is_err());
        a.remove(&ids[..1]).unwrap();
        assert_eq!(a.list().len(), 1);
        assert!(a.get(&ids[0]).is_err());
    }

    #[test]
    fn recordings_of_other_programs() {
        let mut v1 = String::from(
            "Application,ProcessID,SwapChainAddress,MsBetweenPresents,MsBetweenDisplayChange\n",
        );
        for i in 0..200 {
            v1 += &format!(
                "game.exe,1,0x1,10.0,{}\nother.exe,2,0x2,{},5\n",
                if i % 2 == 0 { "20.0" } else { "0" },
                if i < 5 { "5" } else { "NA" }
            );
        }
        let d = import("file", &v1).unwrap();
        assert_eq!(d.session.game.name, "game");
        assert!((d.session.stats.avg_fps - 100.0).abs() < 0.01);
        assert!((d.session.displayed.unwrap().avg_fps - 50.0).abs() < 0.01);
        assert!(!d.points.is_empty());
        assert!(
            import("x", "//comment\nApplication,FrameTime\na,8\na,8\n")
                .unwrap()
                .session
                .displayed
                .is_none()
        );
        assert!(import("x", "").is_err() && import("x", "a,b\n1,2").is_err());
    }
}
