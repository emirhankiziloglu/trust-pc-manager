//! Saved passwords: a shortcut types one into the window in front.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use trust_core::passwords::{Password, Vault};
use trust_core::typing::{self, Stopped, Target};
use trust_core::{Error, Result};

use crate::{State, shortcuts, tray};

/// Held while a password is being typed.
#[derive(Default)]
pub struct Typing(Mutex<()>);

#[derive(Serialize)]
pub struct List {
    items: Vec<Password>,
    refused: Vec<String>,
}

/// Returns at once: the shortcut thread must not wait.
pub fn type_it(app: &AppHandle, id: String) {
    let target = Target::in_front();
    if target.pid == std::process::id() {
        // Never into our own window.
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<Typing>();
        // Pressed again while still typing.
        let Ok(_busy) = state.0.try_lock() else { return };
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
    Ok(List { items: Vault::default().list()?, refused: shortcuts::refused(app) })
}

pub fn save(app: &AppHandle, item: Password) -> Result<()> {
    shortcuts::check_password(app, item.shortcut)?;
    let vault = Vault::default();
    let saved = vault.save(item, |id, all| {
        if shortcuts::register(app, all).iter().any(|r| r == id) { Err(Error::ShortcutTaken(String::new())) } else { Ok(()) }
    });
    if saved.is_err()
        && let Ok(items) = vault.list()
    {
        shortcuts::register(app, &items);
    }
    saved
}

pub fn remove(app: &AppHandle, id: &str) -> Result<()> {
    let vault = Vault::default();
    vault.remove(id)?;
    shortcuts::register(app, &vault.list()?);
    Ok(())
}
