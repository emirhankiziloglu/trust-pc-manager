//! Commands of the game booster page.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;
use tauri::AppHandle;
use trust_core::advice::{self, Advice, Limiter};
use trust_core::audio::{self, Device};
use trust_core::background::Program;
use trust_core::booster::{Helper, Live};
use trust_core::display::{self, Screen};
use trust_core::elevate::{self, Op};
use trust_core::frames::{self, Access};
use trust_core::gaming::{self, GameRef, GamingState, Preset, Profile, Step};
use trust_core::library::{self, Game};
use trust_core::network::{self, Link, Pinger};
use trust_core::sessions::{self, Archive, Details, Difference, Session, Verdict};
use trust_core::util::Progress;
use trust_core::{Ctx, Error, Result, changes::Restored, icons, ops};

use crate::automation::{refresh, with};
use crate::commands::{off_thread, settings_of};
use crate::jobs;

const WAIT: Duration = Duration::from_secs(20);

#[tauri::command]
pub async fn booster_live() -> Result<Live> {
    off_thread(|| {
        with(WAIT, |e, _| {
            e.watched = true;
            e.live().clone()
        })
    })
    .await
}

#[derive(Serialize)]
pub struct Status {
    access: Access,
    /// Changes of an ended profile that could not be put back yet.
    unfinished: usize,
    /// The processor has cores that games like better, so keeping others off them can matter.
    two_kinds_of_cores: bool,
}

#[tauri::command]
pub async fn booster_status() -> Result<Status> {
    off_thread(|| {
        Ok(Status {
            access: frames::access(),
            unfinished: gaming::unfinished(),
            two_kinds_of_cores: !trust_core::tuning::background_cores(&trust_core::tuning::cores())
                .is_empty(),
        })
    })
    .await
}

#[tauri::command]
pub async fn booster_games(app: AppHandle) -> Result<Vec<Game>> {
    off_thread(move || Ok(library::games(&settings_of(&app).booster.manual))).await
}
#[tauri::command]
pub async fn booster_pictures(app: AppHandle) -> Result<HashMap<String, String>> {
    off_thread(move || {
        Ok(icons::for_games(&library::games(
            &settings_of(&app).booster.manual,
        )))
    })
    .await
}
#[tauri::command]
pub async fn booster_programs() -> Result<Vec<Program>> {
    off_thread(|| with(WAIT, |e, s| e.programs(s))).await
}
#[tauri::command]
pub async fn file_icons(paths: Vec<PathBuf>) -> Result<HashMap<PathBuf, String>> {
    off_thread(move || Ok(icons::for_files(&paths))).await
}

/// Exactly what switching on would change right now.
#[tauri::command]
pub async fn booster_plan(
    app: AppHandle,
    preset: Option<Preset>,
    game: Option<GameRef>,
) -> Result<Vec<Step>> {
    off_thread(move || {
        let mut s = settings_of(&app);
        if let Some(p) = preset {
            s.booster.preset = p;
        }
        let boost = s.boost(game).unwrap_or_default();
        gaming::preview(&boost)
    })
    .await
}

/// By hand, for one game or for whatever is played. Stays until it is ended by hand.
#[tauri::command]
pub async fn booster_start(app: AppHandle, game: Option<GameRef>) -> Result<Option<GamingState>> {
    jobs::run(app, "profile", move |app, _| {
        let s = settings_of(app);
        let mut boost = s.boost(game.clone()).unwrap_or_default();
        boost.game = game;
        ops::set_boost(Profile::Gaming, &boost, false)?;
        refresh();
        Ok(gaming::active())
    })
    .await
}

/// The emergency button.
#[tauri::command]
pub async fn booster_restore() -> Result<Restored> {
    off_thread(|| {
        let r = ops::restore_everything();
        refresh();
        r
    })
    .await
}

#[tauri::command]
pub async fn booster_allow(on: bool) -> Result<Access> {
    off_thread(move || {
        elevate::run(&Op::AllowTracing { on }, &Ctx::quiet())?;
        Ok(frames::access())
    })
    .await
}

/// Counts with administrator rights until the game ends, for people who do not want to change their account.
#[tauri::command]
pub async fn booster_helper(on: bool) -> Result<()> {
    off_thread(move || {
        let helper = if on { Some(Helper::start()?) } else { None };
        with(WAIT, |e, _| e.use_helper(helper))
    })
    .await
}

#[tauri::command]
pub async fn bench_start(game: String, runs: u32, seconds: u32) -> Result<()> {
    off_thread(move || with(WAIT, move |e, _| e.start_bench(&game, runs, seconds))?).await
}
#[tauri::command]
pub async fn bench_stop() -> Result<()> {
    off_thread(|| with(WAIT, |e, s| e.stop_bench(s))).await
}

#[derive(Serialize)]
pub struct Bench {
    id: String,
    game: GameRef,
    start: u64,
    runs: usize,
    /// Every run sat at the refresh rate, so average FPS had no room to rise.
    capped: bool,
    verdict: Verdict,
    differences: Vec<Difference>,
    sessions: Vec<Session>,
}

#[derive(Serialize)]
pub struct Overview {
    sessions: Vec<Session>,
    benches: Vec<Bench>,
    /// How much slower the newest session of a game is than its earlier ones, in percent.
    slower: HashMap<String, f32>,
}

#[tauri::command]
pub async fn sessions_list() -> Result<Overview> {
    off_thread(|| {
        let list = Archive::default().list();
        let mut by: Vec<(String, Vec<Session>)> = vec![];
        for s in &list {
            let Some(b) = &s.bench else { continue };
            match by.iter_mut().find(|g| g.0 == b.id) {
                Some(g) => g.1.push(s.clone()),
                None => by.push((b.id.clone(), vec![s.clone()])),
            }
        }
        let benches = by.into_iter().map(|(id, all)| {
            let (with, without): (Vec<_>, Vec<_>) = all
                .iter()
                .cloned()
                .partition(|s| s.bench.as_ref().is_some_and(|b| b.boosted));
            let differences = sessions::compare(&without, &with);
            Bench {
                id,
                game: all[0].game.clone(),
                start: all[all.len() - 1].start,
                runs: with.len().min(without.len()),
                verdict: sessions::overall(&differences),
                capped: all.iter().all(advice::capped),
                differences,
                sessions: all,
            }
        });
        let slower = list
            .iter()
            .filter_map(|s| Some((s.game.id.clone(), sessions::regression(&list, &s.game.id)?)))
            .collect();
        Ok(Overview {
            benches: benches.collect(),
            slower,
            sessions: list,
        })
    })
    .await
}

#[derive(Serialize)]
pub struct Opened {
    #[serde(flatten)]
    details: Details,
    limiter: Limiter,
    advice: Vec<Advice>,
}

#[tauri::command]
pub async fn session_get(id: String) -> Result<Opened> {
    off_thread(move || {
        let details = Archive::default().get(&id)?;
        Ok(Opened {
            limiter: advice::limiter(&details.session),
            advice: advice::for_session(&details.session),
            details,
        })
    })
    .await
}
#[tauri::command]
pub async fn sessions_remove(ids: Vec<String>) -> Result<()> {
    off_thread(move || Archive::default().remove(&ids)).await
}
#[tauri::command]
pub async fn sessions_export(ids: Vec<String>, path: PathBuf) -> Result<()> {
    off_thread(move || {
        if path.is_absolute() {
            Archive::default().export(&ids, &path)
        } else {
            Err(Error::Invalid(path.display().to_string()))
        }
    })
    .await
}
#[tauri::command]
pub async fn session_import(path: PathBuf) -> Result<Session> {
    off_thread(move || {
        let csv = path.is_absolute()
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("csv"));
        if !csv || std::fs::metadata(&path)?.len() > 512 << 20 {
            return Err(Error::Invalid(path.display().to_string()));
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let d = sessions::import(&name, &String::from_utf8_lossy(&std::fs::read(&path)?))?;
        Archive::default().add(&d)?;
        Ok(d.session)
    })
    .await
}

#[tauri::command]
pub async fn booster_advice() -> Result<Vec<Advice>> {
    off_thread(|| {
        let list = Archive::default().list();
        let mut out = advice::for_boost(&list);
        let mut seen: Vec<&str> = vec![];
        for s in list
            .iter()
            .filter(|s| s.method != sessions::Method::Imported)
        {
            if seen.len() < 5 && !seen.contains(&s.game.id.as_str()) {
                seen.push(&s.game.id);
                out.extend(sessions::regression(&list, &s.game.id).map(|value| Advice {
                    id: "slower",
                    value,
                    game: Some(s.game.id.clone()),
                    screen: None,
                }));
                out.extend(advice::for_session(s));
            }
        }
        out.extend(advice::for_screens(&display::screens()));
        Ok(out)
    })
    .await
}

#[derive(Serialize)]
pub struct Devices {
    screens: Vec<Screen>,
    sounds: Vec<Device>,
}
#[tauri::command]
pub async fn booster_devices() -> Result<Devices> {
    off_thread(|| {
        Ok(Devices {
            screens: display::screens(),
            sounds: audio::devices().unwrap_or_default(),
        })
    })
    .await
}

#[derive(Serialize)]
pub struct Connection {
    host: String,
    link: Link,
    router: Option<Link>,
}

/// Twenty packets to the chosen address and to the router, side by side.
#[tauri::command]
pub async fn ping_run(app: AppHandle) -> Result<Connection> {
    const COUNT: u32 = 20;
    jobs::run(app, "ping", |app, ctx| {
        let host = settings_of(app).booster.ping_host;
        let far = Pinger::new(&host)?;
        let near = network::gateway().and_then(|g| Pinger::to(g).ok());
        let router = near.map(|p| std::thread::spawn(move || p.run(COUNT, 250, |_| true)));
        let link = far.run(COUNT, 250, |n| {
            ctx.report(Progress {
                percent: Some(n as f32 * 100.0 / COUNT as f32),
                ..Default::default()
            });
            !ctx.cancelled()
        });
        ctx.check()?;
        // Many routers do not answer at all; that says nothing about the connection.
        let router = router
            .and_then(|r| r.join().ok())
            .filter(|l| l.ping.is_some());
        Ok(Connection { host, link, router })
    })
    .await
}
