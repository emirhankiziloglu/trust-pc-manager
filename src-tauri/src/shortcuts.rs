//! All global shortcuts of the app: the screenshot, the text reader and one per saved password.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Emitter, Manager};
use trust_core::hotkeys::{Hotkeys, Shortcut};
use trust_core::passwords::{Password, Vault};
use trust_core::settings::Settings;
use trust_core::{Error, Result};

use crate::{State, passwords, screenshot, tray};

/// Password ids are random, so none can have these names.
pub const SCREENSHOT: &str = "screenshot";
pub const TEXT: &str = "screenshot-text";

pub struct Shortcuts {
    hotkeys: Hotkeys,
    /// Those another program holds, by id.
    refused: Mutex<Vec<String>>,
    /// The user is choosing a shortcut in our window: say who has the keys, do nothing.
    recording: AtomicBool,
}

pub fn start(app: &AppHandle) {
    let handle = app.clone();
    let hotkeys = Hotkeys::start(move |id| pressed(&handle, id));
    app.manage(Shortcuts { hotkeys, refused: Mutex::default(), recording: AtomicBool::new(false) });
    // An unreadable password file is explained on the page itself.
    register(app, &Vault::default().list().unwrap_or_default());
}

fn pressed(app: &AppHandle, id: &str) {
    if app.state::<Shortcuts>().recording.load(Ordering::Relaxed) {
        let _ = app.emit("shortcut", id);
    } else if id == SCREENSHOT || id == TEXT {
        screenshot::take(app, id == TEXT);
    } else {
        passwords::type_it(app, id.to_string());
    }
}

/// Matches the shortcuts to the settings and these passwords. Returns the ids Windows refused.
pub fn register(app: &AppHandle, items: &[Password]) -> Vec<String> {
    let shots = ours(&app.state::<State>().settings.lock().unwrap());
    let all: Vec<(String, Shortcut)> = shots.into_iter().map(|(id, keys)| (id.to_string(), keys)).chain(items.iter().map(|p| (p.id.clone(), p.shortcut))).collect();
    let state = app.state::<Shortcuts>();
    let refused = state.hotkeys.set(all);
    *state.refused.lock().unwrap() = refused.clone();
    refused
}

pub fn refused(app: &AppHandle) -> Vec<String> {
    app.state::<Shortcuts>().refused.lock().unwrap().clone()
}

pub fn record(app: &AppHandle, on: bool) {
    app.state::<Shortcuts>().recording.store(on, Ordering::Relaxed);
}

/// The screenshot shortcuts that are on, by id.
fn ours(s: &Settings) -> Vec<(&'static str, Shortcut)> {
    let shots = &s.screenshots;
    [(shots.enabled, SCREENSHOT, shots.shortcut), (shots.text_enabled, TEXT, shots.text_shortcut)]
        .into_iter()
        .filter_map(|(on, id, keys)| on.then_some((id, keys)))
        .collect()
}

fn name(id: &str, s: &Settings) -> String {
    match (id == TEXT, tray::turkish(s)) {
        (true, true) => "Ekrandaki metni kopyala",
        (true, false) => "Copy text from the screen",
        (false, true) => "Ekran görüntüsü",
        (false, false) => "Screenshot",
    }
    .into()
}

/// Keys our own screenshot has are not "another program".
pub fn check_password(app: &AppHandle, keys: Shortcut) -> Result<()> {
    let s = app.state::<State>().settings.lock().unwrap().clone();
    match ours(&s).into_iter().find(|(_, k)| *k == keys) {
        Some((id, _)) => Err(Error::ShortcutTaken(name(id, &s))),
        None => Ok(()),
    }
}

/// Puts the screenshot shortcuts of `new` in place. When Windows refuses one that changed, the old ones come back.
pub fn change(app: &AppHandle, old: &Settings, new: &Settings) -> Result<()> {
    let (before, after) = (ours(old), ours(new));
    if before == after {
        return Ok(());
    }
    let passwords = Vault::default().list().unwrap_or_default();
    for (i, (_, keys)) in after.iter().enumerate() {
        keys.check()?;
        if let Some((id, _)) = after[..i].iter().find(|(_, k)| k == keys) {
            return Err(Error::ShortcutTaken(name(id, new)));
        }
        if let Some(p) = passwords.iter().find(|p| p.shortcut == *keys) {
            return Err(Error::ShortcutTaken(p.name.clone()));
        }
    }
    let put = |s: &Settings| {
        app.state::<State>().settings.lock().unwrap().screenshots = s.screenshots.clone();
        register(app, &passwords)
    };
    let refused = put(new);
    if after.iter().any(|x| !before.contains(x) && refused.iter().any(|id| id == x.0)) {
        put(old);
        return Err(Error::ShortcutTaken(String::new()));
    }
    Ok(())
}
