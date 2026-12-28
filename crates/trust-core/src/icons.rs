//! Icons of installed programs as small PNG data URIs. Files are only read as data, never started.

use base64::Engine;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::PCWSTR;
use winreg::enums::*;

use crate::apps::{self, App};
use crate::registry::Hive;
use crate::services::{self, Service};
use crate::startup::{self, Source, StartupItem};
use crate::util::{expand_env, wide};
use crate::Result;

/// Drawn at 32 px, so it stays sharp at 150 % display scaling.
const SIDE: u32 = 48;

/// Icon per program id. Programs without a usable icon are left out.
pub fn for_apps(ids: &[String]) -> HashMap<String, String> {
    let wanted: Vec<App> = apps::list().into_iter().filter(|a| ids.contains(&a.id)).collect();
    wanted.par_iter().filter_map(|a| Some((a.id.clone(), data_uri(&of_app(a)?)?))).collect()
}

/// Icon per program name, for lists such as winget's that only know the name.
pub fn for_names(names: &[String]) -> HashMap<String, String> {
    let apps = apps::list();
    names
        .par_iter()
        .filter_map(|n| {
            let uri = apps.iter().filter(|a| same_name(n, &a.name)).find_map(|a| data_uri(&of_app(a)?))?;
            Some((n.clone(), uri))
        })
        .collect()
}

/// Cover from the local cache of Steam, otherwise the icon of the game's program. Nothing is downloaded.
pub fn for_games(games: &[crate::library::Game]) -> HashMap<String, String> {
    let covers = crate::library::covers(games);
    games
        .par_iter()
        .filter_map(|g| {
            let uri = match covers.get(&g.id) {
                Some(jpg) => format!(
                    "data:image/jpeg;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(jpg)
                ),
                None => data_uri(&extract(&crate::library::main_exe(g)?, 0)?)?,
            };
            Some((g.id.clone(), uri))
        })
        .collect()
}

/// Icon per program file.
pub fn for_files(paths: &[PathBuf]) -> HashMap<PathBuf, String> {
    paths
        .par_iter()
        .filter(|p| is_local(p))
        .filter_map(|p| Some((p.clone(), data_uri(&extract(p, 0)?)?)))
        .collect()
}

/// Icon per startup entry id.
pub fn for_startup() -> HashMap<String, String> {
    let apps = apps::list();
    startup::list().par_iter().filter_map(|i| Some((i.id.clone(), data_uri(&of_startup(i, &apps)?)?))).collect()
}

fn of_startup(item: &StartupItem, apps: &[App]) -> Option<Image> {
    use windows::Management::Deployment::PackageManager;
    if item.source == Source::StoreApp {
        let family = item.command.split_once('!')?.0;
        let found = PackageManager::new().ok()?.FindPackagesByUserSecurityIdPackageFamilyName(&Default::default(), &family.into()).ok()?;
        return found.into_iter().find_map(|p| store_logo(&p));
    }
    let exe = item.exe.as_deref().filter(|e| is_local(e));
    // A launcher such as Discord's Update.exe has no icon of its own, the installed program does.
    exe.and_then(|e| extract(e, 0)).or_else(|| of_app(apps.iter().find(|a| same_name(&item.name, &a.name))?))
}

/// Icon per service name. Windows' own services share a few host programs, so they get none.
pub fn for_services() -> Result<HashMap<String, String>> {
    let apps = apps::list();
    let services = services::list()?;
    let of = |s: &Service| {
        let exe = startup::exe_of(s.path.trim_start_matches(r"\??\")).filter(|e| is_local(e))?;
        // Most service programs have no icon of their own; the program they belong to does.
        extract(&exe, 0).or_else(|| of_app(owner(&exe, &apps).or_else(|| apps.iter().find(|a| same_name(&s.display, &a.name)))?))
    };
    Ok(services.par_iter().filter(|s| !s.windows).filter_map(|s| Some((s.name.clone(), data_uri(&of(s)?)?))).collect())
}

/// The installed program whose folder holds this file; the deepest folder wins.
fn owner<'a>(file: &Path, apps: &'a [App]) -> Option<&'a App> {
    apps.iter()
        .filter_map(|a| {
            let icon = apps::display_icon(&a.id).and_then(|s| icon_source(&s));
            let folders = [a.location.clone(), icon.and_then(|(p, _)| p.parent().map(Path::to_path_buf))];
            Some((folders.into_iter().flatten().filter(|f| holds(f, file)).map(|f| f.components().count()).max()?, a))
        })
        .max_by_key(|(depth, _)| *depth)
        .map(|(_, a)| a)
}

fn holds(folder: &Path, file: &Path) -> bool {
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let folder = lower(folder);
    // `C:\Program Files` and its shared folder belong to everybody.
    folder.components().count() > 3 && !folder.ends_with("common files") && lower(file).starts_with(folder)
}

/// winget cuts long names off with "…".
fn same_name(listed: &str, installed: &str) -> bool {
    let (listed, installed) = (listed.trim().to_lowercase(), installed.trim().to_lowercase());
    match listed.strip_suffix('…') {
        Some(start) => start.chars().count() >= 8 && installed.starts_with(start),
        None => listed == installed,
    }
}

struct Image {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn of_app(app: &App) -> Option<Image> {
    if app.store {
        return store(app);
    }
    let registered = apps::display_icon(&app.id).and_then(|s| icon_source(&s));
    let from = |(path, index): (PathBuf, i32)| extract(&path, index);
    registered
        .and_then(from)
        .or_else(|| msi_icon(&app.id).and_then(from))
        .or_else(|| extract(&main_exe(app.location.as_deref()?, &app.name)?, 0))
}

/// `"C:\a\b.exe",-3` becomes path and index.
fn icon_source(text: &str) -> Option<(PathBuf, i32)> {
    let full = expand_env(text.trim()).ok()?;
    let (path, index) = match full.rsplit_once(',') {
        Some((p, i)) if i.trim().parse::<i32>().is_ok() => (p, i.trim().parse().unwrap()),
        _ => (full.as_str(), 0),
    };
    let path = PathBuf::from(path.trim().trim_matches('"'));
    is_local(&path).then_some((path, index))
}

/// Only drive paths: a network path in the registry must not make this program log on to a server.
fn is_local(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_))) && path.is_absolute()
}

/// Windows Installer keeps the icon of a product under its GUID with the digits rearranged.
fn msi_icon(id: &str) -> Option<(PathBuf, i32)> {
    let packed = packed_guid(id.split_once('|')?.1)?;
    let key = Hive::Hklm
        .key()
        .open_subkey_with_flags(format!(r"Software\Classes\Installer\Products\{packed}"), KEY_READ | KEY_WOW64_64KEY)
        .ok()?;
    icon_source(&key.get_value::<String, _>("ProductIcon").ok()?)
}

fn packed_guid(guid: &str) -> Option<String> {
    let hex: Vec<char> = guid.strip_prefix('{')?.strip_suffix('}')?.chars().filter(|&c| c != '-').collect();
    if hex.len() != 32 || !hex.iter().all(char::is_ascii_hexdigit) {
        return None;
    }
    let mut out = String::with_capacity(32);
    let mut at = 0;
    for len in [8, 4, 4].into_iter().chain([2; 8]) {
        out.extend(hex[at..at + len].iter().rev());
        at += len;
    }
    Some(out)
}

/// The exe in the install folder that is named like the program.
fn main_exe(folder: &Path, name: &str) -> Option<PathBuf> {
    if !is_local(folder) {
        return None;
    }
    let plain = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let name = plain(name);
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
        .filter_map(|p| {
            let stem = plain(&p.file_stem()?.to_string_lossy());
            (stem.len() > 2 && (name.contains(&stem) || stem.contains(&name))).then_some((stem.len(), p))
        })
        .max()
        .map(|(_, p)| p)
}

fn extract(path: &Path, index: i32) -> Option<Image> {
    if !path.is_file() {
        return None;
    }
    let file = wide(path);
    let mut icon = HICON::default();
    unsafe {
        let r = SHDefExtractIconW(PCWSTR(file.as_ptr()), index, 0, Some(&mut icon), None, SIDE);
        // S_FALSE: the file has no such icon.
        if r.0 != 0 || icon.is_invalid() {
            return None;
        }
        let image = icon_pixels(icon);
        let _ = DestroyIcon(icon);
        image
    }
}

fn icon_pixels(icon: HICON) -> Option<Image> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let mut image = if info.hbmColor.is_invalid() { None } else { pixels(info.hbmColor) };
        if let Some(img) = &mut image
            && img.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0)
        {
            // Old icons have no alpha channel; the mask says what is transparent (white).
            let mask = pixels(info.hbmMask).filter(|m| m.rgba.len() == img.rgba.len());
            for (i, p) in img.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                p[3] = if mask.as_ref().is_some_and(|m| m.rgba[i * 4] != 0) { 0 } else { 255 };
            }
        }
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        image
    }
}

fn pixels(bitmap: HBITMAP) -> Option<Image> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
            return None;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(dc, bitmap, 0, h as u32, Some(rgba.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if lines != h {
            return None;
        }
        rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
        Some(Image { width: w as u32, height: h as u32, rgba })
    }
}

fn store(app: &App) -> Option<Image> {
    use windows::Management::Deployment::PackageManager;
    let full = app.id.strip_prefix("store|")?;
    let package = PackageManager::new().ok()?.FindPackageByUserSecurityIdPackageFullName(&Default::default(), &full.into()).ok()?;
    store_logo(&package)
}

/// The shell draws a Store app's logo on its own background colour, as in the Start menu.
fn store_logo(package: &windows::ApplicationModel::Package) -> Option<Image> {
    crate::util::com();
    let entry = package.GetAppListEntries().ok()?.into_iter().next()?;
    let item = wide(format!(r"shell:AppsFolder\{}", entry.AppUserModelId().ok()?));
    unsafe {
        let draw = || -> windows::core::Result<Option<Image>> {
            let factory: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(item.as_ptr()), None)?;
            let bitmap = factory.GetImage(SIZE { cx: SIDE as i32, cy: SIDE as i32 }, SIIGBF_ICONONLY)?;
            let image = pixels(bitmap);
            let _ = DeleteObject(bitmap.into());
            Ok(image)
        };
        let mut image = draw().ok().flatten();
        // The shell multiplies colour by alpha, PNG does not.
        for p in image.iter_mut().flat_map(|i| i.rgba.as_chunks_mut::<4>().0) {
            let a = u32::from(p[3]);
            if a > 0 {
                p[..3].iter_mut().for_each(|c| *c = (u32::from(*c) * 255 / a).min(255) as u8);
            }
        }
        if let Some(i) = &mut image {
            back_white_logo(&mut i.rgba);
        }
        image
    }
}

/// A plain white logo is invisible in the light theme, so it gets a dark background.
fn back_white_logo(rgba: &mut [u8]) {
    let pixels = rgba.as_chunks_mut::<4>().0;
    let clear = pixels.iter().any(|p| p[3] == 0);
    if !clear || pixels.iter().any(|p| p[3] > 64 && p[..3].iter().any(|&c| c < 215)) {
        return;
    }
    const BACK: [u32; 3] = [0x3A, 0x44, 0x58];
    for p in pixels {
        let a = u32::from(p[3]);
        for (c, back) in p.iter_mut().zip(BACK) {
            *c = ((u32::from(*c) * a + back * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
}

fn data_uri(image: &Image) -> Option<String> {
    // An invisible icon is worse than none: the UI draws a letter instead.
    if image.rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        return None;
    }
    let out = crate::screenshot::png(image.width, image.height, &image.rgba).ok()?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_sources() {
        assert_eq!(icon_source(r#""C:\A, B\a.exe",-3"#), Some((r"C:\A, B\a.exe".into(), -3)));
        assert_eq!(icon_source(r"C:\A, B\a.ico"), Some((r"C:\A, B\a.ico".into(), 0)));
        assert_eq!(icon_source(r"\\server\share\a.ico,0"), None);
        assert_eq!(icon_source(r"\\?\UNC\server\share\a.ico"), None);
        assert_eq!(icon_source("a.exe"), None);
        assert_eq!(icon_source(""), None);
    }

    #[test]
    fn a_folder_holds_its_own_files_only() {
        let file = Path::new(r"C:\Program Files\Docker\Docker\com.docker.service");
        assert!(holds(Path::new(r"c:\program files\docker\"), file));
        assert!(!holds(Path::new(r"C:\Program Files\Dock"), file));
        assert!(!holds(Path::new(r"C:\Program Files"), file) && !holds(Path::new(r"C:\"), file));
        assert!(!holds(Path::new(r"C:\Program Files\Common Files"), Path::new(r"C:\Program Files\Common Files\A\a.exe")));
    }

    #[test]
    fn names_from_winget() {
        assert!(same_name("Docker Desktop", "Docker desktop "));
        assert!(!same_name("Git", "GitHub CLI"));
        assert!(same_name("Microsoft Visual C++ v14 Redist…", "Microsoft Visual C++ v14 Redistributable (x64)"));
        assert!(!same_name("…", "Git") && !same_name("Mic…", "Microsoft Edge"));
    }

    #[test]
    fn guid_is_packed_like_windows_installer() {
        assert_eq!(packed_guid("{23170F69-40C1-2702-2301-000001000000}").unwrap(), "96F071321C0420723210000010000000");
        assert!(packed_guid("7-Zip").is_none());
        assert!(packed_guid("{é}").is_none());
    }

    #[test]
    fn only_white_logos_get_a_background() {
        let mut white = [255, 255, 255, 255, 0, 0, 0, 0];
        back_white_logo(&mut white);
        assert_eq!(white, [255, 255, 255, 255, 0x3A, 0x44, 0x58, 255]);
        let mut red = [255, 0, 0, 255, 0, 0, 0, 0];
        back_white_logo(&mut red);
        assert_eq!(red, [255, 0, 0, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn reads_an_icon() {
        let img = extract(&crate::util::system_root().join("explorer.exe"), 0).unwrap();
        assert_eq!((img.width, img.height), (SIDE, SIDE));
        assert!(data_uri(&img).unwrap().starts_with("data:image/png;base64,iVBOR"));
        assert!(extract(&crate::util::system_root().join("win.ini"), 0).is_none());
    }
}
