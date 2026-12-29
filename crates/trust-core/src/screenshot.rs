//! Takes pictures of the screens and hands the finished ones to the clipboard, a file or the text reader of Windows.
//! Nothing leaves the PC.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{FOLDERID_Screenshots, KF_FLAG_CREATE, SHGetKnownFolderPath};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, w};

use crate::hotkeys::Shortcut;
use crate::{Error, Result};

/// In pixels of the whole desktop, or of one screen after `within`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    pub(crate) fn of(r: RECT) -> Self {
        Self { x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top }
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    /// The part on this screen, counted from the screen's corner.
    pub fn within(&self, screen: &Area) -> Option<Area> {
        let (left, top) = (self.x.max(screen.x), self.y.max(screen.y));
        let width = (self.x + self.width).min(screen.x + screen.width) - left;
        let height = (self.y + self.height).min(screen.y + screen.height) - top;
        (width > 0 && height > 0).then_some(Area { x: left - screen.x, y: top - screen.y, width, height })
    }
}

pub struct Shot {
    pub screen: Area,
    pub rgba: Vec<u8>,
}

/// Every screen as it looks right now.
pub fn capture() -> Result<Vec<Shot>> {
    unsafe extern "system" fn add(_: HMONITOR, _: HDC, r: *mut RECT, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<Area>)).push(Area::of(*r)) };
        true.into()
    }
    let mut screens: Vec<Area> = vec![];
    unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut screens as isize)) }.ok()?;
    let shots: Vec<Shot> = screens.into_iter().map(|screen| Ok(Shot { screen, rgba: pixels(&screen)? })).collect::<Result<_>>()?;
    if shots.is_empty() { Err(Error::NotFound("screen".into())) } else { Ok(shots) }
}

pub(crate) fn pixels(a: &Area) -> Result<Vec<u8>> {
    let info = BITMAPINFO { bmiHeader: header(a.width, -a.height, 32), ..Default::default() };
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let result = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0).and_then(|bitmap| {
            let old = SelectObject(memory, bitmap.into());
            let copied = BitBlt(memory, 0, 0, a.width, a.height, Some(screen), a.x, a.y, SRCCOPY | CAPTUREBLT);
            let _ = GdiFlush();
            let mut rgba = std::slice::from_raw_parts(bits.cast::<u8>(), a.width as usize * a.height as usize * 4).to_vec();
            for p in rgba.as_chunks_mut::<4>().0 {
                *p = [p[2], p[1], p[0], 255];
            }
            SelectObject(memory, old);
            let _ = DeleteObject(bitmap.into());
            copied.map(|()| rgba)
        });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        Ok(result?)
    }
}

pub(crate) fn header(width: i32, height: i32, bits: u16) -> BITMAPINFOHEADER {
    BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: height,
        biPlanes: 1,
        biBitCount: bits,
        biCompression: BI_RGB.0,
        ..Default::default()
    }
}

/// Visible windows, the front one first.
pub fn windows() -> Vec<Area> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        unsafe {
            if let Some(area) = frame(window) {
                (*(list.0 as *mut Vec<Area>)).push(area);
            }
        }
        true.into()
    }
    let mut list: Vec<Area> = vec![];
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut list as isize)) };
    list
}

fn frame(window: HWND) -> Option<Area> {
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return None;
        }
        // Click-through layers such as game overlays are not what people point at.
        if GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 {
            return None;
        }
        // Windows of sleeping Store apps and other virtual desktops count as visible.
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        let mut class = [0u16; 32];
        let len = GetClassNameW(window, &mut class).max(0) as usize;
        if cloaked != 0 || ["Progman", "WorkerW"].contains(&String::from_utf16_lossy(&class[..len]).as_str()) {
            return None;
        }
        // Without the invisible border people can resize the window with.
        let mut r = RECT::default();
        DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32).ok()?;
        Some(Area::of(r)).filter(|a| a.width > 8 && a.height > 8)
    }
}

pub fn pointer() -> (i32, i32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// A finished picture from the UI. The size is checked, because everything below relies on it.
pub struct Picture<'a> {
    width: u32,
    height: u32,
    rgba: &'a [u8],
}

impl<'a> Picture<'a> {
    pub fn new(width: u32, height: u32, rgba: &'a [u8]) -> Result<Self> {
        let fits = (1..=32_000).contains(&width) && (1..=32_000).contains(&height) && rgba.len() == width as usize * height as usize * 4;
        if fits { Ok(Self { width, height, rgba }) } else { Err(Error::Invalid(format!("picture {width}x{height}"))) }
    }

    pub fn png(&self) -> Result<Vec<u8>> {
        png(self.width, self.height, self.rgba)
    }

    /// 24 bits, last row first: the one form every program can paste.
    fn dib(&self) -> Vec<u8> {
        let h = header(self.width as i32, self.height as i32, 24);
        let row = (self.width as usize * 3).next_multiple_of(4);
        let mut out = Vec::with_capacity(40 + row * self.height as usize);
        out.extend_from_slice(unsafe { std::slice::from_raw_parts((&raw const h).cast::<u8>(), size_of_val(&h)) });
        for line in self.rgba.chunks_exact(self.width as usize * 4).rev() {
            out.extend(line.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]));
            out.resize(out.len().next_multiple_of(4), 0);
        }
        out
    }

    /// Text in the picture, read on this PC with the languages Windows has installed. Empty when there is none.
    pub fn text(&self) -> Result<String> {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| Error::NotFound("OCR".into()))?;
        if self.width.max(self.height) > OcrEngine::MaxImageDimension()? {
            return Err(Error::Invalid(format!("picture {}x{}", self.width, self.height)));
        }
        let buffer = CryptographicBuffer::CreateFromByteArray(self.rgba)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Rgba8, self.width as i32, self.height as i32)?;
        let bitmap = SoftwareBitmap::Convert(&bitmap, BitmapPixelFormat::Bgra8)?;
        let lines = engine.RecognizeAsync(&bitmap)?.join()?.Lines()?;
        Ok(lines.into_iter().filter_map(|l| Some(l.Text().ok()?.to_string())).collect::<Vec<_>>().join("\r\n"))
    }
}

pub(crate) fn png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let failed = |e: png::EncodingError| Error::Io(e.to_string());
    let mut out = vec![];
    let mut png = png::Encoder::new(&mut out, width, height);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.set_compression(png::Compression::Fast);
    let mut writer = png.write_header().map_err(failed)?;
    writer.write_image_data(rgba).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(out)
}

/// The Screenshots folder of Windows, wherever the user or OneDrive moved it.
pub fn default_folder() -> Result<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_CREATE, None)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        text.map(PathBuf::from).map_err(|e| Error::Windows(e.to_string()))
    }
}

/// Who gets Print Screen before us although Windows accepts the shortcut: its own Snipping Tool, or a screenshot
/// program that watches the keyboard. `None` as far as we can tell.
pub fn print_screen_rival() -> Option<&'static str> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Control Panel\Keyboard");
    // Windows 11 has it on until somebody switches it off, Windows 10 the other way round.
    let on = key.and_then(|k| k.get_value::<u32, _>("PrintScreenKeyForSnippingEnabled")).map_or_else(|_| build() >= 22621, |v| v != 0);
    if on {
        return Some("Windows");
    }
    let running = crate::cleaner::running_processes();
    ["Lightshot", "ShareX", "Greenshot", "PicPick", "Flameshot"].into_iter().find(|n| running.contains(&format!("{}.exe", n.to_lowercase())))
}

/// PowerToys watches the keyboard, so Windows accepts its keys for us too. `tool` is the folder of its settings,
/// `process` what runs while it is on.
pub fn powertoys_has(tool: &str, process: &str, keys: &[Shortcut]) -> bool {
    let file = std::env::var_os("LOCALAPPDATA").map(|d| Path::new(&d).join(r"Microsoft\PowerToys").join(tool).join("settings.json"));
    let theirs = file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| powertoys_keys(&t));
    theirs.is_some_and(|k| keys.contains(&k)) && crate::cleaner::running_processes().iter().any(|p| p == process)
}

fn powertoys_keys(settings: &str) -> Option<Shortcut> {
    let v: serde_json::Value = serde_json::from_str(settings).ok()?;
    let k = &v["properties"]["ActivationShortcut"];
    let on = |name: &str| k[name].as_bool().unwrap_or(false);
    Some(Shortcut { ctrl: on("ctrl"), alt: on("alt"), shift: on("shift"), win: on("win"), vk: k["code"].as_u64()?.try_into().ok()? })
}

fn build() -> u32 {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    key.and_then(|k| k.get_value::<String, _>("CurrentBuild")).ok().and_then(|b| b.parse().ok()).unwrap_or(0)
}

/// Named after the time. Never replaces a file.
pub fn save(folder: &Path, png: &[u8]) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let t = unsafe { GetLocalTime() };
    let name = format!("TRust {:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    for n in 1..100 {
        let path = folder.join(if n == 1 { format!("{name}.png") } else { format!("{name} ({n}).png") });
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(png) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(e.into());
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::Io(name))
}

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

pub fn copy_picture(picture: &Picture, png: &[u8]) -> Result<()> {
    let format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    put(&[(format, png), (CF_DIB, &picture.dib())])
}

pub fn copy_text(text: &str) -> Result<()> {
    let bytes: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    put(&[(CF_UNICODETEXT, &bytes)])
}

fn put(items: &[(u32, &[u8])]) -> Result<()> {
    unsafe {
        // The clipboard wants an owner; a window nobody sees will do.
        let owner = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None)?;
        // Another program may be reading it at this moment.
        let mut opened = OpenClipboard(Some(owner));
        for _ in 0..20 {
            if opened.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
            opened = OpenClipboard(Some(owner));
        }
        let done = opened.and_then(|()| {
            let done = EmptyClipboard().and_then(|()| items.iter().try_for_each(|(format, data)| hand_over(*format, data)));
            let _ = CloseClipboard();
            done
        });
        let _ = DestroyWindow(owner);
        Ok(done?)
    }
}

unsafe fn hand_over(format: u32, data: &[u8]) -> windows::core::Result<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        let to = GlobalLock(memory);
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(data.as_ptr(), to.cast(), data.len());
            let _ = GlobalUnlock(memory);
        }
        // Belongs to Windows once accepted.
        SetClipboardData(format, Some(HANDLE(memory.0))).map(drop).inspect_err(|_| drop(GlobalFree(Some(memory))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_powertoys_shortcut() {
        let file = r#"{"properties":{"ActivationShortcut":{"win":false,"ctrl":true,"alt":false,"shift":false,"code":122,"key":""}}}"#;
        assert_eq!(powertoys_keys(file), Some(Shortcut { ctrl: true, alt: false, shift: false, win: false, vk: 0x7A }));
        assert_eq!(powertoys_keys("{}"), None);
    }

    #[test]
    fn a_window_is_cut_at_the_screen_edge() {
        let screen = Area { x: -100, y: 0, width: 100, height: 50 };
        let window = Area { x: -20, y: 40, width: 60, height: 60 };
        assert_eq!(window.within(&screen), Some(Area { x: 80, y: 40, width: 20, height: 10 }));
        assert_eq!(Area { x: 0, ..window }.within(&screen), None);
        assert!(screen.contains(-1, 0) && !screen.contains(0, 0));
    }

    #[test]
    fn a_picture_must_have_the_size_it_claims() {
        assert!(Picture::new(2, 2, &[0; 16]).is_ok());
        assert!(Picture::new(2, 2, &[0; 15]).is_err());
        assert!(Picture::new(0, 2, &[]).is_err());
    }

    #[test]
    fn rows_are_padded_and_upside_down() {
        let rgba = [1, 2, 3, 255, 4, 5, 6, 255];
        let dib = Picture::new(1, 2, &rgba).unwrap().dib();
        assert_eq!(dib[..4], 40u32.to_le_bytes());
        assert_eq!(dib[40..], [6, 5, 4, 0, 3, 2, 1, 0]);
    }

    #[test]
    fn files_are_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let png = png(1, 1, &[9, 9, 9, 255]).unwrap();
        let (a, b) = (save(dir.path(), &png).unwrap(), save(dir.path(), &png).unwrap());
        assert_ne!(a, b);
        assert_eq!(std::fs::read(a).unwrap(), png);
    }
}
