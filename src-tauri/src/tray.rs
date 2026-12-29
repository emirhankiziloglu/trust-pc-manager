use trust_core::settings::Settings;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

const ID: &str = "main";

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

pub fn turkish(s: &Settings) -> bool {
    match s.language.as_str() {
        "tr" => true,
        "en" => false,
        _ => trust_core::util::system_language_is_turkish(),
    }
}

/// Adds, updates or removes the tray icon to match the settings.
pub fn sync(app: &AppHandle, s: &Settings) -> tauri::Result<()> {
    app.remove_tray_by_id(ID);
    if !s.tray {
        return Ok(());
    }
    let (open, shot, color, quit) =
        if turkish(s) { ("Aç", "Ekran görüntüsü al", "Renk seç", "Çıkış") } else { ("Open", "Take a screenshot", "Pick a colour", "Quit") };
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "open", open, true, None::<&str>)?,
            &MenuItem::with_id(app, "shot", shot, true, None::<&str>)?,
            &MenuItem::with_id(app, "color", color, true, None::<&str>)?,
            &MenuItem::with_id(app, "quit", quit, true, None::<&str>)?,
        ],
    )?;
    let mut tray = TrayIconBuilder::with_id(ID).tooltip("TRust PC Manager").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_menu_event(|app, e| match e.id.as_ref() {
        "open" => show(app),
        "shot" => crate::screenshot::take(app, false),
        "color" => crate::colors::pick(app),
        "quit" => app.exit(0),
        _ => {}
    })
    .on_tray_icon_event(|tray, e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            show(tray.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}
