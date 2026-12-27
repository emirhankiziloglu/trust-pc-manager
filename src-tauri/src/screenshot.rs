//! Screenshot: freezes every screen under a window of its own, in which the UI selects and draws.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;
use trust_core::screenshot::{self as core, Area, Picture, Shot};
use trust_core::{Error, Result};

use crate::{State, tray};

const PREFIX: &str = "shot-";

/// The pictures of the screens while the user selects.
#[derive(Default)]
pub struct Screens {
    frozen: Mutex<Vec<Frozen>>,
    /// Only the text is wanted: no toolbar, the chosen area is read at once.
    read: AtomicBool,
}

struct Frozen {
    shot: Shot,
    windows: Vec<Area>,
}

/// What a selection window needs besides the picture.
#[derive(Serialize)]
pub struct Scene {
    width: i32,
    height: i32,
    windows: Vec<Area>,
    turkish: bool,
    read: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Copy,
    Save,
    /// Copies the text in the picture.
    Text,
}

pub fn is_overlay(label: &str) -> bool {
    label.starts_with(PREFIX)
}

fn overlays(app: &AppHandle) -> Vec<WebviewWindow> {
    app.webview_windows().into_values().filter(|w| is_overlay(w.label())).collect()
}

/// Returns at once: the shortcut thread must not wait.
pub fn take(app: &AppHandle, read: bool) {
    let app = app.clone();
    std::thread::spawn(move || {
        if overlays(&app).iter().any(|w| w.is_visible().unwrap_or(false)) {
            return;
        }
        app.state::<Screens>().read.store(read, Ordering::Relaxed);
        if let Err(e) = freeze(&app) {
            close(&app);
            say(&app, ("Ekran görüntüsü alınamadı", "No screenshot taken"), &e.to_string());
        }
    });
}

fn freeze(app: &AppHandle) -> Result<()> {
    let shots = core::capture()?;
    let windows = core::windows();
    let frozen: Vec<Frozen> = shots
        .into_iter()
        .map(|shot| Frozen { windows: windows.iter().filter_map(|w| w.within(&shot.screen)).collect(), shot })
        .collect();
    let screens: Vec<Area> = frozen.iter().map(|f| f.shot.screen).collect();
    *app.state::<Screens>().frozen.lock().unwrap() = frozen;
    for (i, screen) in screens.iter().enumerate() {
        let label = format!("{PREFIX}{i}");
        let failed = |e: tauri::Error| Error::Windows(e.to_string());
        // Kept after the first use, so the next screenshot opens at once.
        let (window, kept) = match app.get_webview_window(&label) {
            Some(w) => (w, true),
            None => (build(app, &label).map_err(failed)?, false),
        };
        place(&window, screen).map_err(failed)?;
        if kept {
            window.emit_to(&label, "shot", ()).map_err(failed)?;
        }
    }
    Ok(())
}

fn build(app: &AppHandle, label: &str) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App("shot.html".into()))
        .title("TRust PC Manager")
        // Until the picture is drawn there is nothing to see, instead of a white flash.
        .transparent(true)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .build()
}

fn place(window: &WebviewWindow, screen: &Area) -> tauri::Result<()> {
    // Twice: on the way to a screen with another scale Windows resizes the window.
    for _ in 0..2 {
        window.set_position(PhysicalPosition::new(screen.x, screen.y))?;
        window.set_size(PhysicalSize::new(screen.width as u32, screen.height as u32))?;
    }
    Ok(())
}

fn with_frozen<T>(window: &WebviewWindow, read: impl FnOnce(&mut Frozen) -> T) -> Result<T> {
    let index = window.label().strip_prefix(PREFIX).and_then(|i| i.parse::<usize>().ok());
    let state = window.state::<Screens>();
    let mut all = state.frozen.lock().unwrap();
    index.and_then(|i| all.get_mut(i)).map(read).ok_or_else(|| Error::NotFound(window.label().into()))
}

pub fn scene(window: &WebviewWindow) -> Result<Scene> {
    let turkish = tray::turkish(&window.state::<State>().settings.lock().unwrap());
    let read = window.state::<Screens>().read.load(Ordering::Relaxed);
    with_frozen(window, |f| Scene { width: f.shot.screen.width, height: f.shot.screen.height, windows: f.windows.clone(), turkish, read })
}

/// The picture itself, handed over once.
pub fn pixels(window: &WebviewWindow) -> Result<Vec<u8>> {
    with_frozen(window, |f| std::mem::take(&mut f.shot.rgba))
}

/// The UI has drawn the picture.
pub fn ready(window: &WebviewWindow) -> Result<()> {
    let screen = with_frozen(window, |f| f.shot.screen)?;
    let (x, y) = core::pointer();
    let shown = window.show().and_then(|()| if screen.contains(x, y) { window.set_focus() } else { Ok(()) });
    shown.map_err(|e| Error::Windows(e.to_string()))
}

pub fn close(app: &AppHandle) {
    for w in overlays(app) {
        let _ = w.hide();
        let _ = w.emit_to(w.label(), "shot-over", ());
    }
    app.state::<Screens>().frozen.lock().unwrap().clear();
}

pub fn finish(app: &AppHandle, action: Action, picture: &Picture) -> Result<()> {
    close(app);
    let options = app.state::<State>().settings.lock().unwrap().screenshots.clone();
    let save = |png: &[u8]| core::save(&options.folder.clone().map_or_else(core::default_folder, Ok)?, png);
    let done = match action {
        Action::Copy => picture.png().and_then(|png| {
            core::copy_picture(picture, &png)?;
            if options.save_copies { save(&png).map(drop) } else { Ok(()) }
        }),
        Action::Save => picture.png().and_then(|png| save(&png)).map(|path| say(app, ("Ekran görüntüsü kaydedildi", "Screenshot saved"), &path.display().to_string())),
        Action::Text => picture.text().and_then(|text| {
            if text.is_empty() {
                say(app, ("Metin bulunamadı", "No text found"), "");
                return Ok(());
            }
            core::copy_text(&text)?;
            say(app, ("Metin kopyalandı", "Text copied"), &text.chars().take(120).collect::<String>());
            Ok(())
        }),
    };
    // The selection is gone, so a notification is the only place left to say it.
    if let Err(e) = &done {
        say(app, ("Ekran görüntüsü işlenemedi", "The screenshot could not be used"), &e.to_string());
    }
    done
}

fn say(app: &AppHandle, (tr, en): (&str, &str), body: &str) {
    let turkish = tray::turkish(&app.state::<State>().settings.lock().unwrap());
    let _ = app.notification().builder().title(if turkish { tr } else { en }).body(body).show();
}
