//! What the UI calls: engine + administrator rights + history, in one place.

use serde::Serialize;
use std::path::PathBuf;

use crate::changes::Restored;
use crate::cleaner::{self, CleanOptions, CleanReport};
use crate::elevate::{self, Op, Reply};
use crate::gaming::{self, Boost, Profile};
use crate::journal::{Entry, Journal, Kind, Status, Undo};
use crate::privacy::{self, Before};
use crate::repair::{RepairReport, Tool};
use crate::safety::{Guard, Policy};
use crate::services::{self, StartType};
use crate::settings::Settings;
use crate::util::now_ms;
use crate::{Ctx, Error, Result, catalog, dev, leftovers, monitor, recycle, startup, winget};

fn log(e: Entry) -> Result<String> {
    Journal::default().add(e)
}

fn unexpected() -> Error {
    Error::Command("unexpected answer from the helper".into())
}

fn log_clean(kind: Kind, ids: &[String], r: &CleanReport) -> Result<()> {
    if r.files == 0 && r.skipped == 0 && r.not_run.is_empty() {
        return Ok(());
    }
    let mut e = Entry::new(kind, ids.join(", "))
        .sized(r.files, r.bytes)
        .detail(r.not_run.iter().map(|(id, why)| format!("{id}: {why}")).collect());
    if r.files == 0 && !r.not_run.is_empty() {
        e = e.status(Status::Failed);
    } else if !r.not_run.is_empty() {
        e = e.status(Status::Partial);
    }
    if !r.recycled.is_empty() {
        e = e.undo(Undo::Recycled { paths: r.recycled.clone(), keys: vec![] });
    }
    log(e).map(|_| ())
}

/// Cleans user rules here and machine rules in the helper. Declining UAC skips only the latter.
pub fn clean(ids: &[String], scanned_at: u64, s: &Settings, ctx: &Ctx) -> Result<CleanReport> {
    let (admin, user): (Vec<_>, Vec<_>) =
        cleaner::rules().iter().filter(|r| ids.contains(&r.id)).partition(|r| r.admin);
    let names = |v: &[&cleaner::Rule]| v.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
    let (admin, user) = (names(&admin), names(&user));
    let guard = Guard::new(&s.protected);
    let mut total = cleaner::clean(&user, &CleanOptions { scanned_at, recycle: s.recycle_junk }, &guard, ctx)?;
    if !admin.is_empty() && !ctx.cancelled() {
        let op = Op::Clean { ids: admin.clone(), scanned_at, protected: s.protected.clone() };
        match elevate::run(&op, ctx) {
            Ok(Reply::Clean(r)) => total.merge(r),
            Ok(_) => return Err(unexpected()),
            Err(e) => total.not_run.extend(admin.iter().map(|id| (id.clone(), e.to_string()))),
        }
    }
    let dev = cleaner::rules().iter().filter(|r| ids.contains(&r.id)).all(|r| r.group == "developer");
    log_clean(if dev { Kind::DevClean } else { Kind::Clean }, ids, &total)?;
    Ok(total)
}

/// `--maintenance`: only rules that are allowed to run unattended, whatever the settings file says.
pub fn scheduled_run() -> Result<CleanReport> {
    let s = crate::settings::load();
    let ids: Vec<String> =
        cleaner::schedulable().iter().map(|r| r.id.clone()).filter(|id| s.schedule.rules.contains(id)).collect();
    let opt = CleanOptions { scanned_at: now_ms(), recycle: s.recycle_junk };
    let r = cleaner::clean(&ids, &opt, &Guard::new(&s.protected), &Ctx::quiet())?;
    log_clean(Kind::Scheduled, &ids, &r)?;
    Ok(r)
}

pub fn set_startup(id: &str, enabled: bool) -> Result<()> {
    let item = startup::find(id)?;
    if item.admin {
        elevate::run(&Op::Startup { id: id.into(), enabled }, &Ctx::quiet())?;
    } else {
        startup::set_enabled(id, enabled)?;
    }
    log(Entry::new(Kind::Startup, item.name)
        .detail(vec![if enabled { "enabled" } else { "disabled" }.into()])
        .undo(Undo::Startup { id: id.into(), enabled: item.enabled }))?;
    Ok(())
}

pub fn set_service_start(name: &str, start: StartType) -> Result<()> {
    let old = services::start_type(name)?;
    elevate::run(&Op::ServiceStart { name: name.into(), start }, &Ctx::quiet())?;
    let text = |s: StartType| serde_json::to_value(s).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
    log(Entry::new(Kind::Service, services::display_name(name))
        .detail(vec![format!("{} → {}", text(old), text(start))])
        .undo(Undo::Service { name: name.into(), start: old }))?;
    Ok(())
}

pub fn set_service_running(name: &str, run: bool) -> Result<()> {
    elevate::run(&Op::ServiceRun { name: name.into(), run }, &Ctx::quiet())?;
    let what = if run { "started" } else { "stopped" };
    log(Entry::new(Kind::Service, services::display_name(name)).detail(vec![what.into()]))?;
    Ok(())
}

/// Runs a list of operations with at most one UAC prompt.
fn batch(ops: Vec<Op>, ctx: &Ctx) -> Vec<Result<Reply>> {
    let n = ops.len();
    if n == 0 {
        return vec![];
    }
    match elevate::run(&Op::Batch { ops }, ctx) {
        Ok(Reply::Batch(r)) if r.len() == n => r,
        Ok(_) => vec![Err(unexpected()); n],
        Err(e) => vec![Err(e); n],
    }
}

fn tweak_kind(id: &str) -> Kind {
    if privacy::is_preference(id) { Kind::Preference } else { Kind::Privacy }
}

/// Failed ids with the reason. An empty list means everything worked.
pub type Failures = Vec<(String, Error)>;

pub fn apply_tweaks(ids: &[String], ctx: &Ctx) -> Result<Failures> {
    let mut failed = vec![];
    let mut admin = vec![];
    let mut done = |id: &str, r: Result<Before>| -> Result<()> {
        match r {
            Ok(before) => {
                privacy::announce(id);
                log(Entry::new(tweak_kind(id), id)
                    .detail(vec!["applied".into()])
                    .undo(Undo::Privacy { id: id.into(), before }))?;
            }
            Err(e) => failed.push((id.to_string(), e)),
        }
        Ok(())
    };
    for id in ids {
        let t = privacy::find(id)?;
        if privacy::state(t).applied {
            continue;
        }
        if t.admin() { admin.push(id.clone()) } else { done(id, privacy::apply(id))? }
    }
    let replies = batch(admin.iter().map(|id| Op::TweakApply { id: id.clone() }).collect(), ctx);
    for (id, r) in admin.iter().zip(replies) {
        done(id, r.and_then(|r| if let Reply::Before(b) = r { Ok(b) } else { Err(unexpected()) }))?;
    }
    Ok(failed)
}

/// Back to the value from before our change, or to the Windows default if we never changed it.
pub fn revert_tweak(id: &str) -> Result<()> {
    let j = Journal::default();
    let ours = j.list().into_iter().find_map(|e| match e.undo {
        Some(Undo::Privacy { id: i, before }) if i == id => Some((e.id, before)),
        _ => None,
    });
    let (entry, before) = match ours {
        Some((e, b)) => (Some(e), b),
        None => (None, privacy::windows_default(id)?),
    };
    put_back_tweak(id, &before)?;
    match entry {
        Some(e) => j.mark_undone(&e),
        None => log(Entry::new(tweak_kind(id), id).detail(vec!["reverted".into()])).map(|_| ()),
    }
}

fn put_back_tweak(id: &str, before: &Before) -> Result<()> {
    if privacy::find(id)?.admin() {
        elevate::run(&Op::TweakRevert { id: id.into(), before: before.clone() }, &Ctx::quiet())?;
    } else {
        privacy::revert(id, before)?;
    }
    privacy::announce(id);
    Ok(())
}

/// Files from the disk or duplicate results. The caller has checked that they came from a scan.
pub fn recycle_files(paths: &[PathBuf], s: &Settings) -> Result<CleanReport> {
    let guard = Guard::new(&s.protected);
    let mut ok = vec![];
    let mut r = CleanReport::default();
    let mut bytes = std::collections::HashMap::new();
    for p in paths {
        match guard.check(p, Policy::UserPicked) {
            Ok(()) => {
                bytes.insert(p.clone(), std::fs::symlink_metadata(p).map_or(0, |m| m.len()));
                ok.push(p.clone());
            }
            Err(e) => r.not_run.push((p.display().to_string(), e.to_string())),
        }
    }
    r.recycled = recycle::send(&ok)?;
    r.files = r.recycled.len() as u64;
    r.skipped = (ok.len() - r.recycled.len()) as u64;
    r.bytes = r.recycled.iter().filter_map(|p| bytes.get(p)).sum();
    if r.files > 0 {
        log(Entry::new(Kind::Recycle, r.recycled[0].display().to_string())
            .sized(r.files, r.bytes)
            .detail(r.recycled.iter().map(|p| p.display().to_string()).collect())
            .undo(Undo::Recycled { paths: r.recycled.clone(), keys: vec![] }))?;
    }
    Ok(r)
}

pub fn remove_leftovers(app: &str, items: &[leftovers::Leftover], s: &Settings) -> Result<CleanReport> {
    let mut r = CleanReport::default();
    let mut keys = vec![];
    let (registry, folders): (Vec<_>, Vec<_>) = items.iter().partition(|i| i.registry);
    let (admin, user): (Vec<_>, Vec<_>) = folders.iter().partition(|i| i.admin);
    let paths = |v: &[&&leftovers::Leftover]| v.iter().map(|i| PathBuf::from(&i.path)).collect::<Vec<_>>();
    let mut take = |list: Vec<PathBuf>, res: Result<Vec<PathBuf>>| match res {
        Ok(gone) => {
            r.skipped += (list.len() - gone.len()) as u64;
            r.recycled.extend(gone);
        }
        Err(e) => r.not_run.extend(list.iter().map(|p| (p.display().to_string(), e.to_string()))),
    };
    if !user.is_empty() {
        let list = paths(&user);
        let res = leftovers::remove_folders(&list, &Guard::new(&s.protected));
        take(list, res);
    }
    if !admin.is_empty() {
        let list = paths(&admin);
        let op = Op::Leftovers { paths: list.clone(), protected: s.protected.clone() };
        let res = elevate::run(&op, &Ctx::quiet())
            .and_then(|x| if let Reply::Paths(p) = x { Ok(p) } else { Err(unexpected()) });
        take(list, res);
    }
    for k in registry {
        match leftovers::remove_key(&k.path) {
            Ok(t) => keys.push(t),
            Err(e) => r.not_run.push((k.path.clone(), e.to_string())),
        }
    }
    r.files = (r.recycled.len() + keys.len()) as u64;
    r.bytes = folders.iter().filter(|i| r.recycled.contains(&PathBuf::from(&i.path))).map(|i| i.size).sum();
    if r.files > 0 {
        let mut detail: Vec<String> = r.recycled.iter().map(|p| p.display().to_string()).collect();
        detail.extend(keys.iter().map(|(_, t)| format!(r"HKCU\{}", t.name)));
        log(Entry::new(Kind::Leftovers, app)
            .sized(r.files, r.bytes)
            .detail(detail)
            .undo(Undo::Recycled { paths: r.recycled.clone(), keys }))?;
    }
    Ok(r)
}

pub fn remove_artifacts(items: &[dev::Artifact], s: &Settings, ctx: &Ctx) -> Result<CleanReport> {
    let guard = Guard::new(&s.protected);
    let mut r = CleanReport::default();
    let mut detail = vec![];
    for a in items {
        if ctx.cancelled() {
            break;
        }
        ctx.message(a.path.display().to_string());
        match dev::remove(&a.path, &guard) {
            Ok(()) => {
                r.files += 1;
                r.bytes += a.size;
                detail.push(a.path.display().to_string());
            }
            Err(e) => r.not_run.push((a.path.display().to_string(), e.to_string())),
        }
    }
    if r.files > 0 {
        log(Entry::new(Kind::DevClean, detail[0].clone()).sized(r.files, r.bytes).detail(detail))?;
    }
    Ok(r)
}

pub fn end_process(pid: u32, started: u64) -> Result<()> {
    let name = monitor::end_process(pid, started)?;
    log(Entry::new(Kind::Process, name)).map(|_| ())
}

pub fn run_repair(tool: Tool, ctx: &Ctx) -> Result<RepairReport> {
    let result = elevate::run(&Op::Repair { tool }, ctx)
        .and_then(|r| if let Reply::Repair(r) = r { Ok(r) } else { Err(unexpected()) });
    if let Ok(r) = &result {
        let name = serde_json::to_value(tool)?.as_str().unwrap_or_default().to_string();
        let status = if r.ok { Status::Done } else { Status::Failed };
        log(Entry::new(Kind::Repair, name).status(status).detail(r.lines.clone()))?;
    }
    result
}

pub fn create_restore_point() -> Result<()> {
    elevate::run(&Op::RestorePoint, &Ctx::quiet())?;
    log(Entry::new(Kind::RestorePoint, "Windows")).map(|_| ())
}

pub fn upgrade_app(id: &str, name: &str, ctx: &Ctx) -> Result<()> {
    log_winget(Kind::Update, name, winget::upgrade(id, ctx))
}

pub fn install_app(id: &str, ctx: &Ctx) -> Result<()> {
    let app = catalog::find(id)?;
    log_winget(Kind::Install, app.name, winget::install(app.id, ctx))
}

fn log_winget(kind: Kind, name: &str, r: Result<()>) -> Result<()> {
    match &r {
        Err(Error::Cancelled) => {}
        Ok(()) => drop(log(Entry::new(kind, name))?),
        Err(e) => drop(log(Entry::new(kind, name).status(Status::Failed).detail(vec![e.to_string()]))?),
    }
    r
}

pub fn set_profile(profile: Profile, s: &Settings, automatic: bool) -> Result<()> {
    set_boost(profile, &s.boost(None).unwrap_or_default(), automatic)
}

pub fn set_boost(profile: Profile, boost: &Boost, automatic: bool) -> Result<()> {
    let name = serde_json::to_value(profile)?
        .as_str()
        .unwrap_or_default()
        .to_string();
    let ended = gaming::activate(profile, boost, automatic)?;
    let Some(state) = ended else {
        return forget_profiles();
    };
    let how = if automatic { "automatic" } else { "manual" };
    let game = state.game.iter().map(|g| g.name.clone());
    let detail = std::iter::once(how.into())
        .chain(game)
        .chain(state.notes.clone())
        .collect();
    log(Entry::new(Kind::Gaming, name)
        .detail(detail)
        .undo(Undo::Gaming { state }))
    .map(|_| ())
}

/// The profile is over, so its "undo" has nothing left to put back.
fn forget_profiles() -> Result<()> {
    let j = Journal::default();
    for e in j
        .list()
        .iter()
        .filter(|e| matches!(e.undo, Some(Undo::Gaming { .. })))
    {
        j.mark_undone(&e.id)?;
    }
    Ok(())
}

/// The emergency button: ends whatever is active and tries again what failed before.
pub fn restore_everything() -> Result<Restored> {
    let out = match gaming::deactivate() {
        Err(Error::NotFound(_)) => Restored::default(),
        r => r?,
    };
    if out.failed.is_empty() {
        forget_profiles()?;
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize)]
pub struct UndoReport {
    /// Things that could not be put back.
    pub failed: Vec<String>,
}

pub fn undo(id: &str) -> Result<UndoReport> {
    let j = Journal::default();
    let e = j.get(id)?;
    let mut failed = vec![];
    match e.undo.ok_or_else(|| Error::NotFound("undo data".into()))? {
        Undo::Recycled { paths, keys } => {
            if !paths.is_empty() {
                failed.extend(recycle::restore(&paths, e.time.saturating_sub(3_600_000))?.iter().map(|p| p.display().to_string()));
            }
            for (hive, tree) in keys {
                crate::registry::import_tree(hive, &tree)?;
            }
        }
        Undo::Startup { id, enabled } => {
            if startup::find(&id)?.admin {
                elevate::run(&Op::Startup { id, enabled }, &Ctx::quiet())?;
            } else {
                startup::set_enabled(&id, enabled)?;
            }
        }
        Undo::Service { name, start } => {
            elevate::run(&Op::ServiceStart { name, start }, &Ctx::quiet())?;
        }
        Undo::Privacy { id, before } => put_back_tweak(&id, &before)?,
        Undo::Gaming { .. } => {
            failed.extend(
                gaming::deactivate()?
                    .failed
                    .into_iter()
                    .map(|(what, why)| format!("{what}: {why}")),
            );
        }
    }
    j.mark_undone(id)?;
    Ok(UndoReport { failed })
}
