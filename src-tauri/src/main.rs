#![windows_subsystem = "windows"]

mod automation;
mod booster;
mod colors;
mod commands;
mod jobs;
mod passwords;
mod screenshot;
mod shortcuts;
mod tray;

use std::path::PathBuf;
use std::sync::Mutex;

use trust_core::apps::App;
use trust_core::dev::Artifact;
use trust_core::disk::Tree;
use trust_core::dupes::Group;
use trust_core::leftovers::Leftover;
use trust_core::monitor::Monitor;
use trust_core::settings::{self, Settings};
use trust_core::{elevate, gaming, ops, schedule, util};
use tauri::{Manager, RunEvent, WindowEvent};

/// Results the UI refers to. Deleting works only on what is stored here, never on a path from the UI alone.
#[derive(Default)]
pub struct State {
    pub settings: Mutex<Settings>,
    pub monitor: Mutex<Option<Monitor>>,
    pub tree: Mutex<Option<Tree>>,
    pub groups: Mutex<Vec<Group>>,
    pub artifacts: Mutex<Vec<Artifact>>,
    pub leftovers: Mutex<Option<(App, Vec<Leftover>)>>,
    pub jobs: jobs::Jobs,
}

pub fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

/// Undo what the app set up outside its own folder. Called by the uninstaller.
fn cleanup() {
    let _ = schedule::sync(&settings::Schedule { enabled: false, ..Default::default() }, &exe());
    let _ = commands::set_autostart(false);
    let _ = ops::restore_everything();
}

/// The app was called Pakla Cleaner before. Its settings and undo history are taken over once; the old files stay.
fn adopt_old_data() {
    let new = util::data_dir();
    let Some(base) = new.parent().filter(|_| !cfg!(debug_assertions) && !new.exists()) else { return };
    let old = base.join("PaklaCleaner");
    if old.join("history.json").exists() || old.join("settings.json").exists() {
        let _ = std::fs::create_dir_all(&new);
        for f in ["settings.json", "history.json"] {
            let _ = std::fs::copy(old.join(f), new.join(f));
        }
    }
}

/// Shortcuts and automatic profiles only work while the app runs, so it starts with Windows, quietly in the tray.
/// Done once, also for copies from before this was the default. Switching it off in Settings is final.
fn start_with_windows_once(s: &mut Settings) {
    if s.autostart_offered || cfg!(debug_assertions) || commands::set_autostart(true).is_err() {
        return;
    }
    (s.tray, s.start_with_windows, s.autostart_offered) = (true, true, true);
    let _ = settings::save(s);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--elevated") => {
            let ok = args.get(1).is_some_and(|b| elevate::helper_main(b).is_ok());
            std::process::exit(if ok { 0 } else { 1 });
        }
        Some("--maintenance") => std::process::exit(if ops::scheduled_run().is_ok() { 0 } else { 1 }),
        Some("--cleanup") => return cleanup(),
        Some("--watchdog") => {
            let ok = args
                .get(1)
                .and_then(|p| p.parse().ok())
                .is_some_and(|p| gaming::watchdog(p).is_ok());
            std::process::exit(if ok { 0 } else { 1 });
        }
        _ => {}
    }
    adopt_old_data();
    // Puts back what a killed copy or a power cut left behind. Leaves a living copy alone.
    let _ = gaming::app_ended();
    gaming::use_watchdog();
    let hidden = args.iter().any(|a| a == "--tray");

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| tray::show(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(State { settings: Mutex::new(settings::load()), ..Default::default() })
        .manage(passwords::Typing::default())
        .manage(screenshot::Screens::default())
        .manage(colors::Picking::default())
        .invoke_handler(commands::handler())
        .setup(move |app| {
            let s = {
                let state = app.state::<State>();
                let mut s = state.settings.lock().unwrap();
                start_with_windows_once(&mut s);
                s.clone()
            };
            tray::sync(app.handle(), &s)?;
            // A window that stays hidden without a tray icon could never be opened again.
            if !(hidden && s.tray) {
                tray::show(app.handle());
            }
            shortcuts::start(app.handle());
            automation::start(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else { return };
            if screenshot::is_overlay(window.label()) {
                api.prevent_close();
                screenshot::close(window.app_handle());
            } else if window.label() == colors::EDITOR {
                api.prevent_close();
                colors::close(window.app_handle());
            } else if window.state::<State>().settings.lock().unwrap().tray {
                api.prevent_close();
                let _ = window.hide();
            } else {
                // The hidden windows of the other tools would keep the app running.
                window.app_handle().exit(0);
            }
        })
        .build(tauri::generate_context!())
        .expect("the app could not start")
        .run(|_, event| {
            if let RunEvent::Exit = event {
                automation::quit();
            }
        });
}
