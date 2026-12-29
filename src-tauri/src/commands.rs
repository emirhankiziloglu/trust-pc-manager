//! Thin layer between the UI and trust-core.

use std::collections::HashMap;
use std::path::PathBuf;

use trust_core::cleaner::{self, CleanReport, Rule, Scan};
use trust_core::dev::Artifact;
use trust_core::disk::{FileType, LargeFile, View};
use trust_core::dupes::Group;
use trust_core::gaming::{self, GamingState, Profile};
use trust_core::apps::Outcome;
use trust_core::journal::{Entry, Journal, Kind, Status};
use trust_core::leftovers::Leftover;
use trust_core::monitor::{self, Monitor, Process, Sample, Volume};
use trust_core::passwords::{Password, Vault};
use trust_core::privacy::{self, TweakState};
use trust_core::registry::{self, Hive, Raw, Snapshot};
use trust_core::repair::{RepairReport, Tool};
use trust_core::safety::Guard;
use trust_core::services::{self, Service, StartType};
use trust_core::settings::{self, Settings};
use trust_core::startup::{self, StartupItem};
use trust_core::winget::{self, Update};
use trust_core::{Error, Result, apps, catalog, dev, disk, dupes, icons, leftovers, ops, scan, schedule, util};
use serde::Serialize;
use tauri::ipc::{Invoke, InvokeBody, Request, Response};
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_updater::UpdaterExt;
use zeroize::Zeroizing;

use crate::{State, automation, booster, colors, jobs, passwords, screenshot, shortcuts, tray};

pub fn settings_of(app: &AppHandle) -> Settings {
    app.state::<State>().settings.lock().unwrap().clone()
}
fn guard_of(app: &AppHandle) -> Guard {
    Guard::new(&settings_of(app).protected)
}

/// Short blocking calls: own thread, no progress.
pub async fn off_thread<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| Err(Error::Command(e.to_string())))
}

#[derive(Serialize)]
struct Info {
    version: String,
    elevated: bool,
    turkish: bool,
    settings: Settings,
    schedulable: Vec<String>,
}

#[tauri::command]
fn app_info(app: AppHandle) -> Info {
    Info {
        version: app.package_info().version.to_string(),
        elevated: util::is_elevated(),
        turkish: util::system_language_is_turkish(),
        settings: settings_of(&app),
        schedulable: cleaner::schedulable().iter().map(|r| r.id.clone()).collect(),
    }
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn set_autostart(on: bool) -> Result<()> {
    registry::write(&Snapshot {
        hive: Hive::Hkcu,
        path: RUN.into(),
        name: "TRustPCManager".into(),
        value: on.then(|| Raw::string(&format!("\"{}\" --tray", crate::exe().display()))),
    })
}

/// Saves only after Windows accepted every change, so the switches never show something untrue.
#[tauri::command]
async fn settings_set(app: AppHandle, settings: Settings) -> Result<Settings> {
    let handle = app.clone();
    let saved = off_thread(move || {
        let old = settings_of(&handle);
        let mut new = settings;
        let allowed: Vec<&str> = cleaner::schedulable().iter().map(|r| r.id.as_str()).collect();
        new.schedule.rules.retain(|r| allowed.contains(&r.as_str()));
        new.protected.retain(|p| p.is_absolute());
        new.start_with_windows &= new.tray;
        new.booster.manual.retain(|m| {
            m.exe.is_absolute()
                && m.exe
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        });
        new.screenshots.folder = new.screenshots.folder.filter(|f| f.is_absolute());
        if new.schedule != old.schedule {
            schedule::sync(&new.schedule, &crate::exe())?;
        }
        if new.start_with_windows != old.start_with_windows {
            set_autostart(new.start_with_windows)?;
        }
        new.colors.check()?;
        shortcuts::change(&handle, &old, &new)?;
        settings::save(&new)?;
        *handle.state::<State>().settings.lock().unwrap() = new.clone();
        if (&new.automation, &new.booster) != (&old.automation, &old.booster) {
            automation::refresh();
        }
        Ok((new.tray != old.tray || new.language != old.language, new))
    })
    .await?;
    if saved.0 {
        let (h, s) = (app.clone(), saved.1.clone());
        app.run_on_main_thread(move || drop(tray::sync(&h, &s))).map_err(|e| Error::Command(e.to_string()))?;
    }
    Ok(saved.1)
}

#[tauri::command]
fn cancel(app: AppHandle, job: String) {
    app.state::<State>().jobs.cancel(&job)
}

// ---- cleaning ----

#[tauri::command]
fn rules() -> Vec<Rule> {
    cleaner::rules().to_vec()
}
#[tauri::command]
async fn smart_scan(app: AppHandle) -> Result<scan::SmartReport> {
    jobs::run(app, "scan", |app, ctx| scan::run(&guard_of(app), ctx)).await
}
#[tauri::command]
async fn junk_scan(app: AppHandle, ids: Vec<String>) -> Result<Scan> {
    jobs::run(app, "junk", move |app, ctx| cleaner::scan(&ids, &guard_of(app), ctx)).await
}
#[tauri::command]
async fn clean(app: AppHandle, ids: Vec<String>, scanned_at: u64) -> Result<CleanReport> {
    jobs::run(app, "clean", move |app, ctx| ops::clean(&ids, scanned_at, &settings_of(app), ctx)).await
}

// ---- startup and services ----

#[tauri::command]
async fn startup_list() -> Result<Vec<StartupItem>> {
    off_thread(|| Ok(startup::list())).await
}
#[tauri::command]
async fn startup_icons() -> Result<HashMap<String, String>> {
    off_thread(|| Ok(icons::for_startup())).await
}
#[tauri::command]
async fn startup_set(id: String, enabled: bool) -> Result<()> {
    off_thread(move || ops::set_startup(&id, enabled)).await
}
#[tauri::command]
async fn services_list() -> Result<Vec<Service>> {
    off_thread(services::list).await
}
#[tauri::command]
async fn services_icons() -> Result<HashMap<String, String>> {
    off_thread(icons::for_services).await
}
#[tauri::command]
async fn service_start(name: String, start: StartType) -> Result<()> {
    off_thread(move || ops::set_service_start(&name, start)).await
}
#[tauri::command]
async fn service_run(name: String, run: bool) -> Result<()> {
    off_thread(move || ops::set_service_running(&name, run)).await
}

// ---- monitoring ----

fn with_monitor<T>(app: &AppHandle, f: impl FnOnce(&mut Monitor) -> T) -> T {
    f(app.state::<State>().monitor.lock().unwrap().get_or_insert_with(Monitor::default))
}
#[tauri::command]
async fn monitor_sample(app: AppHandle) -> Result<Sample> {
    off_thread(move || Ok(with_monitor(&app, Monitor::sample))).await
}
#[tauri::command]
async fn processes(app: AppHandle) -> Result<Vec<Process>> {
    off_thread(move || Ok(with_monitor(&app, Monitor::processes))).await
}
#[tauri::command]
async fn process_end(pid: u32, started: u64) -> Result<()> {
    off_thread(move || ops::end_process(pid, started)).await
}
#[tauri::command]
async fn volumes() -> Result<Vec<Volume>> {
    off_thread(|| Ok(monitor::list_volumes())).await
}

// ---- programs ----

#[tauri::command]
async fn apps_list() -> Result<Vec<apps::App>> {
    off_thread(|| Ok(apps::list())).await
}

/// Separate from the list, so the names never wait for the icons.
#[tauri::command]
async fn apps_icons(ids: Vec<String>) -> Result<HashMap<String, String>> {
    off_thread(move || Ok(icons::for_apps(&ids))).await
}

#[tauri::command]
async fn apps_icons_by_name(names: Vec<String>) -> Result<HashMap<String, String>> {
    off_thread(move || Ok(icons::for_names(&names))).await
}

#[derive(Serialize)]
struct Uninstalled {
    removed: bool,
    leftovers: Vec<Leftover>,
    /// Folder that is still complete although the uninstaller said it was done.
    untouched: Option<PathBuf>,
}

#[tauri::command]
async fn app_uninstall(app: AppHandle, id: String) -> Result<Uninstalled> {
    jobs::run(app, "uninstall", move |app, ctx| {
        // Read before the uninstall: afterwards name and folder are gone.
        let target = apps::list().into_iter().find(|a| a.id == id).ok_or_else(|| Error::NotFound(id.clone()))?;
        let kept = |untouched| Ok(Uninstalled { removed: false, leftovers: vec![], untouched });
        match apps::uninstall(&id, ctx)? {
            Outcome::Removed => {}
            Outcome::Kept => return kept(None),
            Outcome::Untouched(folder) => {
                let entry = Entry::new(Kind::Uninstall, target.name).status(Status::Failed);
                Journal::default().add(entry.detail(vec![folder.display().to_string()]))?;
                return kept(Some(folder));
            }
        }
        Journal::default().add(Entry::new(Kind::Uninstall, target.name.clone()))?;
        let rest = apps::list();
        let found = leftovers::find(&target, &rest, &guard_of(app), ctx)?;
        *app.state::<State>().leftovers.lock().unwrap() = Some((target, found.clone()));
        Ok(Uninstalled { removed: true, leftovers: found, untouched: None })
    })
    .await
}
#[tauri::command]
async fn leftovers_remove(app: AppHandle, paths: Vec<String>) -> Result<CleanReport> {
    off_thread(move || {
        let state = app.state::<State>();
        let (target, found) = state.leftovers.lock().unwrap().take().ok_or_else(|| Error::NotFound("scan".into()))?;
        let items: Vec<Leftover> = found.into_iter().filter(|l| paths.contains(&l.path)).collect();
        ops::remove_leftovers(&target.name, &items, &settings_of(&app))
    })
    .await
}

// ---- disk ----

#[derive(Serialize)]
struct DiskReport {
    view: View,
    largest: Vec<LargeFile>,
    types: Vec<FileType>,
    denied: u64,
}

#[tauri::command]
async fn disk_analyze(app: AppHandle, root: PathBuf) -> Result<DiskReport> {
    jobs::run(app, "disk", move |app, ctx| {
        let tree = disk::analyze(&root, ctx)?;
        let report = DiskReport {
            view: tree.view(tree.root())?,
            largest: tree.largest.clone(),
            types: tree.types.clone(),
            denied: tree.denied,
        };
        *app.state::<State>().tree.lock().unwrap() = Some(tree);
        Ok(report)
    })
    .await
}
#[tauri::command]
async fn disk_view(app: AppHandle, path: PathBuf) -> Result<View> {
    off_thread(move || {
        let state = app.state::<State>();
        let tree = state.tree.lock().unwrap();
        tree.as_ref().ok_or_else(|| Error::NotFound("scan".into()))?.view(&path)
    })
    .await
}
/// Only files from the "largest files" list of the last analysis.
#[tauri::command]
async fn disk_recycle(app: AppHandle, paths: Vec<PathBuf>) -> Result<CleanReport> {
    off_thread(move || {
        let state = app.state::<State>();
        let mut tree = state.tree.lock().unwrap();
        let tree = tree.as_mut().ok_or_else(|| Error::NotFound("scan".into()))?;
        if let Some(p) = paths.iter().find(|p| !tree.contains_file(p)) {
            return Err(Error::Blocked(p.display().to_string()));
        }
        let r = ops::recycle_files(&paths, &settings_of(&app))?;
        tree.forget(&r.recycled);
        Ok(r)
    })
    .await
}
#[tauri::command]
async fn dupes_find(app: AppHandle, roots: Vec<PathBuf>, min_size: u64) -> Result<Vec<Group>> {
    jobs::run(app, "dupes", move |app, ctx| {
        let mut g = dupes::find(&roots, min_size, &guard_of(app), ctx)?;
        g.truncate(2000);
        *app.state::<State>().groups.lock().unwrap() = g.clone();
        Ok(g)
    })
    .await
}
#[tauri::command]
async fn dupes_remove(app: AppHandle, paths: Vec<PathBuf>) -> Result<CleanReport> {
    off_thread(move || {
        let state = app.state::<State>();
        let mut groups = state.groups.lock().unwrap();
        dupes::validate(&groups, &paths)?;
        let r = ops::recycle_files(&paths, &settings_of(&app))?;
        for g in groups.iter_mut() {
            g.files.retain(|f| !r.recycled.contains(&f.path));
        }
        groups.retain(|g| g.files.len() > 1);
        Ok(r)
    })
    .await
}
#[tauri::command]
async fn dev_scan(app: AppHandle, root: PathBuf) -> Result<Vec<Artifact>> {
    jobs::run(app, "dev", move |app, ctx| {
        let a = dev::scan(&root, &guard_of(app), ctx)?;
        *app.state::<State>().artifacts.lock().unwrap() = a.clone();
        Ok(a)
    })
    .await
}
#[tauri::command]
async fn dev_remove(app: AppHandle, paths: Vec<PathBuf>) -> Result<CleanReport> {
    jobs::run(app, "dev", move |app, ctx| {
        let state = app.state::<State>();
        let items: Vec<Artifact> =
            state.artifacts.lock().unwrap().iter().filter(|a| paths.contains(&a.path)).cloned().collect();
        ops::remove_artifacts(&items, &settings_of(app), ctx)
    })
    .await
}
/// Opens Explorer with the item selected. Nothing is started.
#[tauri::command]
fn reveal(path: PathBuf) -> Result<()> {
    use std::os::windows::process::CommandExt;
    if !path.is_absolute() || !path.exists() || path.to_string_lossy().contains('"') {
        return Err(Error::NotFound(path.display().to_string()));
    }
    let arg = if path.is_dir() { format!("\"{}\"", path.display()) } else { format!("/select,\"{}\"", path.display()) };
    std::process::Command::new(util::system_root().join("explorer.exe")).raw_arg(arg).spawn()?;
    Ok(())
}
/// Fixed list of Windows Settings pages and our own project pages.
#[tauri::command]
fn open_page(page: String) -> Result<()> {
    let target = match page.as_str() {
        "security" => "windowsdefender:",
        "windows_update" => "ms-settings:windowsupdate",
        "storage" => "ms-settings:storagesense",
        "recycle_bin" => "shell:RecycleBinFolder",
        "system_protection" => "ms-settings:about",
        "game_mode" => "ms-settings:gaming-gamemode",
        "display" => "ms-settings:display",
        "keyboard" => "ms-settings:easeofaccess-keyboard",
        "project" => "https://github.com/emirhankiziloglu/trust-pc-manager",
        "trustdpi" => "https://github.com/emirhankiziloglu/trustdpi/releases/latest",
        _ => return Err(Error::Invalid(page)),
    };
    std::process::Command::new(util::system_root().join("explorer.exe")).arg(target).spawn()?;
    Ok(())
}

/// The old Control Panel windows, which still hold settings the Settings app lacks. Fixed list.
#[tauri::command]
fn open_panel(panel: String) -> Result<()> {
    let args: &[&str] = match panel.as_str() {
        "network" => &["ncpa.cpl"],
        "sound" => &["mmsys.cpl"],
        "power" => &["powercfg.cpl"],
        "mouse" => &["main.cpl"],
        "programs" => &["appwiz.cpl"],
        "system" => &["sysdm.cpl"],
        "time" => &["timedate.cpl"],
        "printers" => &["printers"],
        "all" => &[],
        _ => return Err(Error::Invalid(panel)),
    };
    std::process::Command::new(util::system32("control.exe")).args(args).spawn()?;
    Ok(())
}

// ---- privacy, profiles, repair, updates ----

#[tauri::command]
async fn tweaks_list() -> Result<Vec<TweakState>> {
    off_thread(|| Ok(privacy::list())).await
}
#[tauri::command]
async fn preferences_list() -> Result<Vec<TweakState>> {
    off_thread(|| Ok(privacy::preferences())).await
}
#[tauri::command]
async fn tweaks_apply(app: AppHandle, ids: Vec<String>) -> Result<ops::Failures> {
    jobs::run(app, "privacy", move |_, ctx| ops::apply_tweaks(&ids, ctx)).await
}
#[tauri::command]
async fn tweak_revert(id: String) -> Result<()> {
    off_thread(move || ops::revert_tweak(&id)).await
}
#[tauri::command]
async fn profile_get() -> Result<Option<GamingState>> {
    off_thread(|| Ok(gaming::active())).await
}
#[tauri::command]
async fn profile_set(app: AppHandle, profile: Profile) -> Result<Option<GamingState>> {
    jobs::run(app, "profile", move |app, _| {
        ops::set_profile(profile, &settings_of(app), false)?;
        automation::refresh();
        Ok(gaming::active())
    })
    .await
}
#[tauri::command]
async fn repair_run(app: AppHandle, tool: Tool) -> Result<RepairReport> {
    jobs::run(app, "repair", move |_, ctx| ops::run_repair(tool, ctx)).await
}
#[tauri::command]
async fn updates_list(app: AppHandle) -> Result<Vec<Update>> {
    jobs::run(app, "updates", |_, ctx| winget::updates(ctx)).await
}
#[tauri::command]
async fn update_app(app: AppHandle, id: String, name: String) -> Result<()> {
    jobs::run(app, "upgrade", move |_, ctx| ops::upgrade_app(&id, &name, ctx)).await
}
#[tauri::command]
fn catalog_list() -> &'static [catalog::App] {
    catalog::APPS
}
#[tauri::command]
async fn catalog_installed(app: AppHandle) -> Result<Vec<String>> {
    jobs::run(app, "installed", |_, ctx| winget::installed(ctx)).await
}
#[tauri::command]
async fn catalog_install(app: AppHandle, id: String) -> Result<()> {
    jobs::run(app, "install", move |_, ctx| ops::install_app(&id, ctx)).await
}

// ---- passwords ----

#[tauri::command]
async fn passwords_list(app: AppHandle) -> Result<passwords::List> {
    off_thread(move || passwords::list(&app)).await
}
#[tauri::command]
async fn password_secret(id: String) -> Result<Option<Zeroizing<String>>> {
    off_thread(move || Ok(Vault::default().get(&id)?.secret)).await
}
#[tauri::command]
async fn password_save(app: AppHandle, item: Password) -> Result<()> {
    off_thread(move || passwords::save(&app, item)).await
}
#[tauri::command]
async fn password_remove(app: AppHandle, id: String) -> Result<()> {
    off_thread(move || passwords::remove(&app, &id)).await
}

#[tauri::command]
fn shortcut_record(app: AppHandle, on: bool) {
    shortcuts::record(&app, on)
}

// ---- screenshot ----

#[derive(Serialize)]
struct ShotInfo {
    folder: PathBuf,
    /// Shortcuts another program has, by id.
    refused: Vec<String>,
    /// Who gets Print Screen first, when that key alone is the shortcut.
    rival: Option<&'static str>,
    /// PowerToys' Text Extractor has one of the shortcuts too.
    powertoys: bool,
}

#[tauri::command]
async fn shot_info(app: AppHandle) -> Result<ShotInfo> {
    off_thread(move || {
        let s = settings_of(&app).screenshots;
        let on: Vec<_> = [(s.enabled, s.shortcut), (s.text_enabled, s.text_shortcut)].into_iter().filter_map(|(on, k)| on.then_some(k)).collect();
        let plain = on
            .iter()
            .any(|k| k.vk == 0x2C && !(k.ctrl || k.alt || k.shift || k.win));
        Ok(ShotInfo {
            folder: s.folder.map_or_else(trust_core::screenshot::default_folder, Ok)?,
            refused: shortcuts::refused(&app),
            rival: if plain { trust_core::screenshot::print_screen_rival() } else { None },
            powertoys: trust_core::screenshot::powertoys_has("TextExtractor", "powertoys.powerocr.exe", &on),
        })
    })
    .await
}
#[tauri::command]
fn shot_take(app: AppHandle) {
    screenshot::take(&app, false)
}
#[tauri::command]
async fn shot_scene(window: WebviewWindow) -> Result<screenshot::Scene> {
    screenshot::scene(&window)
}
#[tauri::command]
async fn shot_pixels(window: WebviewWindow) -> Result<Response> {
    screenshot::pixels(&window).map(Response::new)
}
#[tauri::command]
async fn shot_ready(window: WebviewWindow) -> Result<()> {
    screenshot::ready(&window)
}
#[tauri::command]
async fn shot_close(app: AppHandle) {
    screenshot::close(&app)
}
#[tauri::command]
async fn shot_copy_text(text: String) -> Result<()> {
    off_thread(move || trust_core::screenshot::copy_text(&text)).await
}
/// The picture is the raw body; what to do with it is in the headers.
#[tauri::command]
async fn shot_finish(app: AppHandle, request: Request<'_>) -> Result<()> {
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let action = serde_json::from_value(header("action").into())?;
    let size = |name| header(name).parse::<u32>().map_err(|_| Error::Invalid(name.into()));
    let (width, height) = (size("width")?, size("height")?);
    let InvokeBody::Raw(rgba) = request.body() else { return Err(Error::Invalid("body".into())) };
    let rgba = rgba.clone();
    off_thread(move || screenshot::finish(&app, action, &trust_core::screenshot::Picture::new(width, height, &rgba)?)).await
}

// ---- history ----

#[tauri::command]
async fn history_list() -> Result<Vec<Entry>> {
    off_thread(|| Ok(Journal::default().list())).await
}
#[tauri::command]
async fn history_undo(id: String) -> Result<ops::UndoReport> {
    off_thread(move || ops::undo(&id)).await
}
#[tauri::command]
async fn history_clear() -> Result<()> {
    off_thread(|| Journal::default().clear()).await
}
#[tauri::command]
async fn restore_point() -> Result<()> {
    off_thread(ops::create_restore_point).await
}

// ---- self update ----

#[derive(Serialize)]
struct NewVersion {
    version: String,
    notes: String,
}

#[tauri::command]
async fn self_update_check(app: AppHandle) -> Result<Option<NewVersion>> {
    let fail = |e: tauri_plugin_updater::Error| Error::Command(e.to_string());
    let found = app.updater().map_err(fail)?.check().await.map_err(fail)?;
    Ok(found.map(|u| NewVersion { version: u.version.clone(), notes: u.body.clone().unwrap_or_default() }))
}
/// Downloads, checks the signature against the built-in key, then hands over to the installer.
#[tauri::command]
async fn self_update_install(app: AppHandle) -> Result<()> {
    use tauri::Emitter;
    let fail = |e: tauri_plugin_updater::Error| Error::Command(e.to_string());
    let update = app.updater().map_err(fail)?.check().await.map_err(fail)?;
    let update = update.ok_or_else(|| Error::NotFound("update".into()))?;
    let (handle, mut got) = (app.clone(), 0u64);
    update
        .download_and_install(
            move |n, total| {
                got += n as u64;
                let percent = total.map(|t| got as f32 * 100.0 / t.max(1) as f32);
                let _ = handle.emit(
                    "progress",
                    serde_json::json!({ "job": "self_update", "percent": percent, "message": "", "items": 0, "bytes": got }),
                );
            },
            || {},
        )
        .await
        .map_err(fail)?;
    app.restart()
}

pub fn handler() -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        app_info,
        settings_set,
        cancel,
        rules,
        smart_scan,
        junk_scan,
        clean,
        startup_list,
        startup_icons,
        startup_set,
        services_list,
        services_icons,
        service_start,
        service_run,
        monitor_sample,
        processes,
        process_end,
        volumes,
        apps_list,
        apps_icons,
        apps_icons_by_name,
        app_uninstall,
        leftovers_remove,
        disk_analyze,
        disk_view,
        disk_recycle,
        dupes_find,
        dupes_remove,
        dev_scan,
        dev_remove,
        reveal,
        open_page,
        tweaks_list,
        preferences_list,
        tweaks_apply,
        tweak_revert,
        profile_get,
        profile_set,
        repair_run,
        updates_list,
        update_app,
        catalog_list,
        catalog_installed,
        catalog_install,
        open_panel,
        passwords_list,
        password_secret,
        password_save,
        password_remove,
        shortcut_record,
        shot_info,
        shot_take,
        shot_scene,
        shot_pixels,
        shot_ready,
        shot_close,
        shot_copy_text,
        shot_finish,
        colors::colors_info,
        colors::colors_pick,
        colors::colors_open,
        colors::colors_scene,
        colors::colors_write,
        colors::colors_add,
        colors::colors_remove,
        colors::colors_export,
        colors::colors_close,
        colors::colors_settings,
        history_list,
        history_undo,
        history_clear,
        restore_point,
        self_update_check,
        self_update_install,
        booster::booster_live,
        booster::booster_status,
        booster::booster_games,
        booster::booster_pictures,
        booster::booster_programs,
        booster::file_icons,
        booster::booster_plan,
        booster::booster_start,
        booster::booster_restore,
        booster::booster_allow,
        booster::booster_helper,
        booster::bench_start,
        booster::bench_stop,
        booster::sessions_list,
        booster::session_get,
        booster::sessions_remove,
        booster::sessions_export,
        booster::session_import,
        booster::booster_advice,
        booster::booster_devices,
        booster::ping_run
    ]
}
