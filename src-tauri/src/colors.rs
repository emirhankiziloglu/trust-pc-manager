//! Colour picker: picks on a thread of its own, copies, and opens the editor window.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Theme, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;
use trust_core::colors::{self as core, Format, History, Rgb};
use trust_core::picker::{self, Click, Options};
use trust_core::settings::Settings;
use trust_core::{Error, Result, screenshot};

use crate::commands::{off_thread, settings_of};
use crate::{shortcuts, tray};

pub const EDITOR: &str = "colors";

#[derive(Default)]
pub struct Picking(AtomicBool);

/// What the shortcut does.
pub fn shortcut(app: &AppHandle) {
    if settings_of(app).colors.open_editor {
        let app = app.clone();
        std::thread::spawn(move || {
            if let Err(e) = open(&app) {
                failed(&app, &e);
            }
        });
    } else {
        pick(app);
    }
}

/// Returns at once: the shortcut thread must not wait.
pub fn pick(app: &AppHandle) {
    if app.state::<Picking>().0.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| picked(&app)));
        app.state::<Picking>().0.store(false, Ordering::Release);
        if let Ok(Err(e)) = done {
            failed(&app, &e);
        }
    });
}

fn picked(app: &AppHandle) -> Result<()> {
    let s = settings_of(app);
    let c = &s.colors;
    close(app);
    if [c.left, c.middle, c.right].contains(&Click::Edit) && app.get_webview_window(EDITOR).is_none() {
        // Made ready while the user aims, so it opens at once. If that fails, opening it says why.
        let app = app.clone();
        std::thread::spawn(move || drop(build(&app)));
    }
    let turkish = tray::turkish(&s);
    let options = Options {
        left: c.left,
        middle: c.middle,
        right: c.right,
        template: c.template().into(),
        show_name: c.show_name,
        change_cursor: c.change_cursor,
        turkish,
        dark: dark(app, &s),
    };
    let Some((color, click)) = picker::pick(&options)? else { return Ok(()) };
    screenshot::copy_text(&core::write(color, &options.template, turkish))?;
    History::default().add(color)?;
    if click == Click::Edit { open(app) } else { Ok(()) }
}

fn dark(app: &AppHandle, s: &Settings) -> bool {
    match s.theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => app.get_webview_window("main").and_then(|w| w.theme().ok()) == Some(Theme::Dark),
    }
}

fn failed(app: &AppHandle, e: &Error) {
    let title = if tray::turkish(&settings_of(app)) { "Renk seçilemedi" } else { "No colour picked" };
    let _ = app.notification().builder().title(title).body(e.to_string()).show();
}

fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, EDITOR, WebviewUrl::App("colors.html".into()))
        .title("TRust PC Manager")
        .inner_size(440.0, 380.0)
        .center()
        .decorations(false)
        .resizable(false)
        .maximizable(false)
        .visible(false)
        .build()
}

fn open(app: &AppHandle) -> Result<()> {
    let show = || {
        // Another thread may be making it at this moment.
        let window = match app.get_webview_window(EDITOR) {
            Some(w) => w,
            None => build(app).or_else(|e| app.get_webview_window(EDITOR).ok_or(e))?,
        };
        window.set_always_on_top(settings_of(app).colors.editor_on_top)?;
        window.emit_to(EDITOR, "colors", ())?;
        window.unminimize()?;
        window.show()?;
        window.set_focus()
    };
    show().map_err(|e: tauri::Error| Error::Windows(e.to_string()))
}

/// Hidden, not destroyed: it opens faster the next time.
pub fn close(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(EDITOR) {
        let _ = w.hide();
    }
}

#[derive(Serialize)]
pub struct Info {
    refused: bool,
    /// PowerToys' own Color Picker has the shortcut too.
    powertoys: bool,
}

/// What the editor shows.
#[derive(Serialize)]
pub struct Scene {
    history: Vec<Rgb>,
    formats: Vec<Format>,
    turkish: bool,
    theme: String,
}

#[tauri::command]
pub async fn colors_info(app: AppHandle) -> Result<Info> {
    off_thread(move || {
        let c = settings_of(&app).colors;
        Ok(Info {
            refused: c.enabled && shortcuts::refused(&app).iter().any(|id| id == shortcuts::COLORS),
            powertoys: c.enabled && screenshot::powertoys_has("ColorPicker", "powertoys.colorpickerui.exe", &[c.shortcut]),
        })
    })
    .await
}
#[tauri::command]
pub fn colors_pick(app: AppHandle) {
    pick(&app)
}
#[tauri::command]
pub async fn colors_open(app: AppHandle) -> Result<()> {
    off_thread(move || open(&app)).await
}
#[tauri::command]
pub async fn colors_scene(app: AppHandle) -> Scene {
    let s = settings_of(&app);
    Scene {
        history: History::default().list(),
        turkish: tray::turkish(&s),
        theme: s.theme,
        formats: s.colors.formats.into_iter().filter(|f| f.shown).collect(),
    }
}
/// The colour written with each template.
#[tauri::command]
pub async fn colors_write(app: AppHandle, color: Rgb, templates: Vec<String>) -> Vec<String> {
    let turkish = tray::turkish(&settings_of(&app));
    templates.iter().map(|t| core::write(color, t, turkish)).collect()
}
#[tauri::command]
pub async fn colors_add(color: Rgb) -> Result<Vec<Rgb>> {
    off_thread(move || History::default().add(color)).await
}
#[tauri::command]
pub async fn colors_remove(colors: Vec<Rgb>) -> Result<Vec<Rgb>> {
    off_thread(move || History::default().remove(&colors)).await
}
#[tauri::command]
pub async fn colors_export(app: AppHandle, colors: Vec<Rgb>, by_format: bool, path: PathBuf) -> Result<()> {
    off_thread(move || {
        if !path.is_absolute() {
            return Err(Error::Invalid(path.display().to_string()));
        }
        let s = settings_of(&app);
        let formats: Vec<Format> = s.colors.formats.iter().filter(|f| f.shown).cloned().collect();
        core::export(&colors, &formats, by_format, tray::turkish(&s), &path)
    })
    .await
}
#[tauri::command]
pub async fn colors_close(app: AppHandle) {
    close(&app)
}
/// The page with the settings, in the main window.
#[tauri::command]
pub async fn colors_settings(app: AppHandle) {
    close(&app);
    tray::show(&app);
    let _ = app.emit_to("main", "go", "colors");
}
