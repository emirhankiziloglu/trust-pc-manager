//! Password shortcuts: Windows reports the keys, the password goes to the window in front.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use trust_core::hotkeys::{Hotkeys, Shortcut};
use trust_core::passwords::{Password, Vault};
use trust_core::typing::{self, Stopped, Target};
use trust_core::{Error, Result};

use crate::{State, tray};

pub struct Passwords {
    hotkeys: Hotkeys,
    /// Shortcuts another program holds, by id.
    refused: Mutex<Vec<String>>,
    typing: Mutex<()>,
}

#[derive(Serialize)]
pub struct List {
    items: Vec<Password>,
    refused: Vec<String>,
}

pub fn start(app: &AppHandle) {
    let handle = app.clone();
    let hotkeys = Hotkeys::start(move |id| pressed(&handle, id.to_string()));
    app.manage(Passwords { hotkeys, refused: Mutex::default(), typing: Mutex::default() });
    // An unreadable file is explained on the page itself.
    if let Ok(items) = Vault::default().list() {
        register(app, &items);
    }
}

fn register(app: &AppHandle, items: &[Password]) -> Vec<String> {
    let state = app.state::<Passwords>();
    let shortcuts: Vec<(String, Shortcut)> = items.iter().map(|p| (p.id.clone(), p.shortcut)).collect();
    let refused = state.hotkeys.set(shortcuts);
    *state.refused.lock().unwrap() = refused.clone();
    refused
}

fn pressed(app: &AppHandle, id: String) {
    let target = Target::in_front();
    if target.pid == std::process::id() {
        // Never into our own window. The shortcut field uses this to say who has the keys.
        let _ = app.emit("shortcut", id);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<Passwords>();
        // Pressed again while still typing.
        let Ok(_busy) = state.typing.try_lock() else { return };
        let turkish = tray::turkish(&app.state::<State>().settings.lock().unwrap());
        let text = match Vault::default().get(&id) {
            Ok(p) => match typing::type_into(target, &p.steps()) {
                Ok(()) => return,
                Err(why) => reason(why, turkish),
            },
            Err(_) if turkish => "Kayıtlı şifreler okunamadı.",
            Err(_) => "The saved passwords could not be read.",
        };
        let title = if turkish { "Şifre yazılmadı" } else { "Password not typed" };
        let _ = app.notification().builder().title(title).body(text).show();
    });
}

fn reason(why: Stopped, turkish: bool) -> &'static str {
    match (why, turkish) {
        (Stopped::Elevated, true) => "Bu pencere yönetici olarak çalışıyor. Windows başka programların ona yazmasına izin vermez.",
        (Stopped::Elevated, false) => "This window runs as administrator. Windows does not let other programs type into it.",
        (Stopped::FocusMoved, true) => "Öne başka bir pencere geçti, yazma durduruldu.",
        (Stopped::FocusMoved, false) => "Another window came to the front, so typing stopped.",
        (Stopped::Refused, true) => "Windows girdiyi kabul etmedi.",
        (Stopped::Refused, false) => "Windows did not accept the input.",
    }
}

pub fn list(app: &AppHandle) -> Result<List> {
    Ok(List { items: Vault::default().list()?, refused: app.state::<Passwords>().refused.lock().unwrap().clone() })
}

pub fn save(app: &AppHandle, item: Password) -> Result<()> {
    let vault = Vault::default();
    let saved = vault.save(item, |id, all| {
        if register(app, all).iter().any(|r| r == id) { Err(Error::ShortcutTaken(String::new())) } else { Ok(()) }
    });
    if saved.is_err()
        && let Ok(items) = vault.list()
    {
        register(app, &items);
    }
    saved
}

pub fn remove(app: &AppHandle, id: &str) -> Result<()> {
    let vault = Vault::default();
    vault.remove(id)?;
    register(app, &vault.list()?);
    Ok(())
}
