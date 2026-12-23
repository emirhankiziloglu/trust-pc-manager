//! Switches profiles when a listed game starts or the PC runs on battery.

use std::time::Duration;

use trust_core::{cleaner, gaming, ops, power};
use tauri::{AppHandle, Emitter, Manager};

use crate::State;

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            let s = app.state::<State>().settings.lock().unwrap().clone();
            let now = gaming::active();
            let wanted = s.automation.game_detect || s.automation.battery_saver;
            // Also runs once after automation was switched off, to end what it started.
            if wanted || now.as_ref().is_some_and(|n| n.automatic) {
                let running = if s.automation.game_detect { cleaner::running_processes() } else { vec![] };
                if let Some(p) = gaming::decide(&s.automation, &running, power::on_battery(), now.as_ref()) {
                    let _ = ops::set_profile(p, &s, true);
                    let _ = app.emit("profile", ());
                }
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}
