//! What a recorded session says about the PC. Fixed rules on measured numbers; nothing leaves this PC.

use serde::Serialize;

use crate::display;
use crate::sessions::{BenchRef, Session, Verdict, compare, overall};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Limiter {
    Gpu,
    Cpu,
    /// A frame limiter or the refresh rate of the screen.
    Cap,
    Unclear,
}

fn steady(s: &Session) -> bool {
    s.stats.p95_ms < 1000.0 / s.stats.avg_fps.max(1.0) * 1.12
}

fn at_refresh(s: &Session) -> bool {
    s.refresh
        .is_some_and(|hz| (0.96..1.005).contains(&(s.stats.avg_fps / hz as f32)))
}

/// Even frames just under the refresh rate while the graphics card still has room: more speed could not show.
/// A game that gets past the refresh rate is not held by it.
pub fn capped(s: &Session) -> bool {
    at_refresh(s) && steady(s) && s.around.gpu.is_none_or(|g| g < 96.5)
}

/// An estimate from load figures, and called that in the app.
pub fn limiter(s: &Session) -> Limiter {
    let (Some(gpu), core) = (s.around.gpu, s.around.cpu_core) else {
        return Limiter::Unclear;
    };
    if capped(s) {
        Limiter::Cap
    } else if gpu >= 93.0 {
        Limiter::Gpu
    } else if gpu < 88.0 && (at_refresh(s) || (steady(s) && core.is_some_and(|c| c < 80.0))) {
        Limiter::Cap
    } else if gpu < 85.0 && core.is_some_and(|c| c >= 80.0) {
        Limiter::Cpu
    } else {
        Limiter::Unclear
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Advice {
    /// Text, expected benefit, risk and the way back are in the UI under this name.
    pub id: &'static str,
    /// The measured number behind it.
    pub value: f32,
    pub game: Option<String>,
    pub screen: Option<String>,
}

fn advice(id: &'static str, value: f32, s: &Session) -> Advice {
    Advice {
        id,
        value,
        game: Some(s.game.id.clone()),
        screen: None,
    }
}

/// For one session, most important first.
pub fn for_session(s: &Session) -> Vec<Advice> {
    let mut out = vec![];
    let a = &s.around;
    let mut above = |id, v: Option<f32>, limit: f32| {
        if let Some(v) = v.filter(|v| *v >= limit) {
            out.push(advice(id, v, s));
        }
    };
    above("gpu_heat", a.gpu_heat, 10.0);
    above("cpu_held_back", a.cpu_held_back, 20.0);
    above("memory", a.mem, 90.0);
    above("vram", a.vram, 95.0);
    above("background", a.others_cpu, 10.0);
    match limiter(s) {
        Limiter::Gpu => out.push(advice("limit_gpu", a.gpu.unwrap_or_default(), s)),
        Limiter::Cpu => out.push(advice("limit_cpu", a.cpu_core.unwrap_or_default(), s)),
        _ => {}
    }
    if s.stats.stutter_time >= 2.0 {
        out.push(advice("stutter", s.stats.stutter_time, s));
    }
    out
}

/// A screen that runs slower than it can.
pub fn for_screens(screens: &[display::Screen]) -> Vec<Advice> {
    screens
        .iter()
        .filter_map(|s| {
            Some(Advice {
                id: "refresh",
                value: display::faster_rate(s)? as f32,
                game: None,
                screen: Some(s.name.clone()),
            })
        })
        .collect()
}

/// Finished comparisons in which the boost did not help.
pub fn for_boost(list: &[Session]) -> Vec<Advice> {
    let mut seen = vec![];
    let mut out = vec![];
    for s in list {
        let Some(BenchRef { id, .. }) = &s.bench else {
            continue;
        };
        // Only the newest comparison of a game counts; the list is newest first.
        if seen.contains(&&s.game.id) {
            continue;
        }
        seen.push(&s.game.id);
        let side = |on: bool| {
            list.iter()
                .filter(|x| {
                    x.bench
                        .as_ref()
                        .is_some_and(|b| b.id == *id && b.boosted == on)
                })
                .cloned()
                .collect::<Vec<_>>()
        };
        let (without, with) = (side(false), side(true));
        // At a frame cap the boost had no room to show anything.
        let capped = without.iter().chain(&with).all(capped);
        let d = compare(&without, &with);
        let change = d.first().map_or(0.0, |d| d.change);
        match overall(&d) {
            Verdict::Worse => out.push(advice("boost_worse", change, s)),
            Verdict::NoDifference if !capped => out.push(advice("boost_useless", change, s)),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::tests::session;

    fn ids(s: &Session) -> Vec<&'static str> {
        for_session(s).iter().map(|a| a.id).collect()
    }

    #[test]
    fn what_holds_the_game_back() {
        let mut s = session("g", 1, 90.0);
        s.stats.p95_ms = 20.0;
        assert_eq!(limiter(&s), Limiter::Unclear);
        s.around.gpu = Some(98.0);
        assert_eq!(limiter(&s), Limiter::Gpu);
        (s.around.gpu, s.around.cpu_core) = (Some(60.0), Some(95.0));
        assert_eq!(limiter(&s), Limiter::Cpu);
        s.stats.avg_fps = 143.5;
        assert_eq!(limiter(&s), Limiter::Cap);
        // Measured in Path of Exile 2 on a 160 Hz screen: dead even, though the card was busy.
        (s.refresh, s.stats.avg_fps, s.stats.p95_ms) = (Some(160), 157.0, 6.8);
        s.around.gpu = Some(93.6);
        assert_eq!(limiter(&s), Limiter::Cap);
        s.around.gpu = Some(99.0);
        assert_eq!(limiter(&s), Limiter::Gpu);
        // The same game with the cap off.
        (s.stats.avg_fps, s.stats.p95_ms, s.around.gpu) = (161.6, 6.6, Some(96.9));
        assert!(!capped(&s));
        assert_eq!(limiter(&s), Limiter::Gpu);
    }

    #[test]
    fn nothing_to_say_without_numbers() {
        assert!(for_session(&session("g", 1, 90.0)).is_empty());
    }

    #[test]
    fn findings_need_a_measured_reason() {
        let mut s = session("g", 1, 90.0);
        s.around.mem = Some(95.0);
        s.around.others_cpu = Some(15.0);
        s.around.gpu_heat = Some(5.0);
        assert_eq!(ids(&s), ["memory", "background"]);
    }

    #[test]
    fn a_boost_that_does_not_help_is_named() {
        let run = |start, fps, id: &str, boosted| Session {
            bench: Some(BenchRef {
                id: id.into(),
                boosted,
            }),
            ..session("g", start, fps)
        };
        let useless = [
            run(8, 100.0, "b", true),
            run(7, 100.0, "b", false),
            run(6, 101.0, "b", true),
            run(5, 100.0, "b", false),
        ];
        assert_eq!(for_boost(&useless)[0].id, "boost_useless");
        let good = [
            run(8, 120.0, "b", true),
            run(7, 100.0, "b", false),
            run(6, 121.0, "b", true),
            run(5, 100.0, "b", false),
        ];
        assert!(for_boost(&good).is_empty());
        assert!(for_boost(&useless[..2]).is_empty());
        let at_the_cap = useless.map(|s| Session {
            refresh: Some(101),
            ..s
        });
        assert!(for_boost(&at_the_cap).is_empty());
    }
}
