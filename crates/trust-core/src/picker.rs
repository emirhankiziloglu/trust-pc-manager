//! Picks a colour from the screen: a small card beside the pointer shows what lies under it, the wheel opens a
//! magnifier. Works like the Color Picker of Microsoft PowerToys (MIT). The mouse is watched only while picking, so the
//! click does not reach the program below. The few keys it knows are registered with Windows; there is no keyboard hook.

use std::cell::{Cell, RefCell};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

use crate::colors::{self, Rgb};
use crate::screenshot::{self, Area, pointer};
use crate::util::wide;
use crate::{Error, Result, hud};

/// What a mouse button does while picking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Click {
    /// Copy the colour and open the editor.
    Edit,
    /// Copy the colour.
    Copy,
    /// Leave without a colour.
    Close,
}

pub struct Options {
    pub left: Click,
    pub middle: Click,
    pub right: Click,
    /// How the card writes the colour.
    pub template: String,
    pub show_name: bool,
    pub change_cursor: bool,
    pub turkish: bool,
    pub dark: bool,
}

enum Event {
    Click(MouseButton),
    Wheel(i32),
    Leave,
    /// Space or Enter: the same as a left click.
    Take,
    /// Direction and how many pixels.
    Move(i32, i32),
}

#[derive(Clone, Copy)]
enum MouseButton {
    Left,
    Middle,
    Right,
}

/// Blocks until the user has chosen. `None`: left without a colour.
pub fn pick(o: &Options) -> Result<Option<(Rgb, Click)>> {
    // Real pixels on every screen, also in a program that is not made for it.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let mut card = Card::new(o)?;
    let mut lens = Lens::new(o.dark)?;
    let input = Input::start()?;
    let _cursor = o.change_cursor.then(CrossCursor::set);
    let every = Duration::from_millis(1000 / refresh_rate());
    let chosen = loop {
        pump();
        let at = pointer();
        let color = lens.color(at).unwrap_or_else(|| under(at));
        card.show(at, color);
        if lens.follow(at) {
            // It came up over the card, which has to stay readable.
            card.layer.shown = false;
        }
        match input.events.recv_timeout(every) {
            Ok(Event::Click(b)) => {
                let click = match b {
                    MouseButton::Left => o.left,
                    MouseButton::Middle => o.middle,
                    MouseButton::Right => o.right,
                };
                break Some(click);
            }
            Ok(Event::Take) => break Some(o.left),
            Ok(Event::Leave) | Err(RecvTimeoutError::Disconnected) => break None,
            Ok(Event::Wheel(turn)) => {
                if lens.level == 0 && turn > 0 {
                    // Otherwise the card would be in the picture.
                    card.layer.hide();
                    unsafe {
                        let _ = DwmFlush();
                        let _ = DwmFlush();
                    }
                }
                lens.turn(turn)?;
            }
            Ok(Event::Move(x, y)) => {
                let _ = unsafe { SetCursorPos(at.0 + x, at.1 + y) };
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    // The pointer may have moved since the last look.
    let at = pointer();
    let color = lens.color(at).unwrap_or_else(|| under(at));
    // Both go away before the button is let go.
    drop((card, lens));
    drop(input);
    Ok(chosen.filter(|c| *c != Click::Close).map(|c| (color, c)))
}

fn pump() {
    let mut m = MSG::default();
    unsafe {
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&m);
        }
    }
}

fn refresh_rate() -> u64 {
    unsafe {
        let dc = GetDC(None);
        let hz = GetDeviceCaps(Some(dc), VREFRESH);
        ReleaseDC(None, dc);
        // 0 and 1 stand for "whatever the hardware does".
        if hz > 1 { hz.min(240) as u64 } else { 60 }
    }
}

fn under((x, y): (i32, i32)) -> Rgb {
    unsafe {
        let dc = GetDC(None);
        let c = GetPixel(dc, x, y).0;
        ReleaseDC(None, dc);
        Rgb(c as u8, (c >> 8) as u8, (c >> 16) as u8)
    }
}

// ---- mouse and keys ----

/// Watches on a thread of its own: Windows waits for it at every movement of the mouse, so it must never be busy.
struct Input {
    events: Receiver<Event>,
    thread: u32,
    handle: Option<JoinHandle<()>>,
}

thread_local! {
    static EVENTS: RefCell<Option<Sender<Event>>> = const { RefCell::new(None) };
    /// Buttons whose press was kept from the program below. Their release is kept from it too, and only theirs.
    static HELD: Cell<u8> = const { Cell::new(0) };
}

const KEYS: [VIRTUAL_KEY; 8] = [VK_ESCAPE, VK_BACK, VK_SPACE, VK_RETURN, VK_LEFT, VK_UP, VK_RIGHT, VK_DOWN];

impl Input {
    fn start() -> Result<Self> {
        let (send, events) = channel();
        let (ready, started) = channel();
        let handle = std::thread::spawn(move || watch(send, &ready));
        let thread = started.recv().map_err(|_| Error::Windows("mouse".into()))??;
        Ok(Self { events, thread, handle: Some(handle) })
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)) };
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn watch(send: Sender<Event>, ready: &Sender<Result<u32>>) {
    EVENTS.set(Some(send.clone()));
    let mut msg = MSG::default();
    unsafe {
        // Creates the message queue, so nothing posted to this thread gets lost.
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
        let hook = match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0) {
            Ok(h) => h,
            Err(e) => {
                let _ = ready.send(Err(e.into()));
                return;
            }
        };
        for (i, k) in KEYS.iter().enumerate() {
            // One that another program holds is no reason to stop: the mouse does it all.
            let _ = RegisterHotKey(None, i as i32, HOT_KEY_MODIFIERS(0), k.0.into());
        }
        let _ = ready.send(Ok(GetCurrentThreadId()));
        // The arrow that is held down, and how far it went last.
        let mut arrow = (0, 0);
        'watch: loop {
            MsgWaitForMultipleObjectsEx(None, 10, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if arrow.1 > 0 && GetAsyncKeyState(KEYS[arrow.0].0.into()) >= 0 {
                arrow = (0, 0);
            }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                match (msg.message, msg.wParam.0) {
                    (WM_APP, _) => break 'watch,
                    (WM_HOTKEY, 0 | 1) => drop(send.send(Event::Leave)),
                    (WM_HOTKEY, 2 | 3) => drop(send.send(Event::Take)),
                    (WM_HOTKEY, key @ 4..=7) => {
                        // Held down it repeats, and goes one pixel further each time.
                        let step = if arrow.0 == key { arrow.1 + 1 } else { 1 };
                        arrow = (key, step);
                        let (x, y) = [(-1, 0), (0, -1), (1, 0), (0, 1)][key - 4];
                        let _ = send.send(Event::Move(x * step, y * step));
                    }
                    _ => {}
                }
            }
        }
        for i in 0..KEYS.len() {
            let _ = UnregisterHotKey(None, i as i32);
        }
        // From here on new clicks pass; only the release of a button we took is still ours.
        EVENTS.set(None);
        let end = Instant::now() + Duration::from_secs(5);
        while HELD.get() != 0 && Instant::now() < end {
            MsgWaitForMultipleObjectsEx(None, 50, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {}
        }
        let _ = UnhookWindowsHookEx(hook);
    }
}

unsafe extern "system" fn mouse(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    let button = |b| (b, 1u8 << b as u8);
    let (down, (b, bit)) = match what.0 as u32 {
        WM_LBUTTONDOWN => (true, button(MouseButton::Left)),
        WM_MBUTTONDOWN => (true, button(MouseButton::Middle)),
        WM_RBUTTONDOWN => (true, button(MouseButton::Right)),
        WM_LBUTTONUP => (false, button(MouseButton::Left)),
        WM_MBUTTONUP => (false, button(MouseButton::Middle)),
        WM_RBUTTONUP => (false, button(MouseButton::Right)),
        WM_MOUSEWHEEL if code == HC_ACTION as i32 => {
            let turn = unsafe { ((*(about.0 as *const MSLLHOOKSTRUCT)).mouseData >> 16) as i16 };
            if tell(Event::Wheel(turn.signum().into())) {
                return LRESULT(1);
            }
            return unsafe { CallNextHookEx(None, code, what, about) };
        }
        _ => return unsafe { CallNextHookEx(None, code, what, about) },
    };
    let ours = code == HC_ACTION as i32 && if down { tell(Event::Click(b)) } else { HELD.get() & bit != 0 };
    if !ours {
        return unsafe { CallNextHookEx(None, code, what, about) };
    }
    HELD.set(if down { HELD.get() | bit } else { HELD.get() & !bit });
    LRESULT(1)
}

/// False once the picker is over.
fn tell(e: Event) -> bool {
    EVENTS.with_borrow(|s| s.as_ref().is_some_and(|s| s.send(e).is_ok()))
}

/// A cross instead of the arrow, in every program, until it is dropped.
struct CrossCursor;

impl CrossCursor {
    fn set() -> Self {
        for which in [OCR_NORMAL, OCR_IBEAM, OCR_HAND] {
            unsafe {
                // Windows destroys the one it is given.
                if let Ok(copy) = LoadCursorW(None, IDC_CROSS).and_then(|c| CopyIcon(HICON(c.0))) {
                    let _ = SetSystemCursor(HCURSOR(copy.0), which);
                }
            }
        }
        Self
    }
}

impl Drop for CrossCursor {
    fn drop(&mut self) {
        let _ = unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    }
}

// ---- drawing ----

fn screen_of((x, y): (i32, i32)) -> (Area, f32) {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut same) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        (Area::of(info.rcMonitor), dpi as f32 / 96.0)
    }
}

/// A window that lets every click through, filled with our own pixels.
struct Layer {
    window: HWND,
    shown: bool,
}

impl Layer {
    fn new() -> Result<Self> {
        Ok(Self { window: hud::overlay()?, shown: false })
    }

    fn put(&mut self, (x, y): (i32, i32), c: &Canvas, opacity: f32) {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO { bmiHeader: screenshot::header(c.width, -c.height, 32), ..Default::default() };
            let mut bits = std::ptr::null_mut();
            if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                std::ptr::copy_nonoverlapping(c.pixels.as_ptr(), bits.cast(), c.pixels.len());
                let old = SelectObject(dc, bitmap.into());
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: (opacity * 255.0) as u8,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                    ..Default::default()
                };
                let (at, size, from) = (POINT { x, y }, SIZE { cx: c.width, cy: c.height }, POINT::default());
                let _ = UpdateLayeredWindow(self.window, None, Some(&at), Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA);
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteDC(dc);
            if !self.shown {
                let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                self.shown = true;
            }
        }
    }

    fn hide(&mut self) {
        let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        self.shown = false;
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

struct Canvas {
    width: i32,
    height: i32,
    /// Blue, green, red, alpha, already multiplied by alpha.
    pixels: Vec<u32>,
}

/// Left, top, width, height.
type Rect = [f32; 4];

impl Canvas {
    fn new(width: i32, height: i32) -> Self {
        Self { width, height, pixels: vec![0; (width * height) as usize] }
    }

    fn blend(&mut self, x: i32, y: i32, c: Rgb, alpha: f32) {
        if alpha <= 0.0 || x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let p = &mut self.pixels[(y * self.width + x) as usize];
        let mix = |shift: u32, v: f32| ((*p >> shift & 0xFF) as f32 * (1.0 - alpha) + v * alpha).round() as u32;
        *p = mix(24, 255.0) << 24 | mix(16, c.0.into()) << 16 | mix(8, c.1.into()) << 8 | mix(0, c.2.into());
    }

    fn rounded(&mut self, r: Rect, radius: f32, c: Rgb, alpha: f32) {
        self.shape(r, 0.0, |d| (0.5 - d).clamp(0.0, 1.0) * alpha, radius, c);
    }

    fn shadow(&mut self, [x, y, w, h]: Rect, radius: f32, scale: f32) {
        let far = 12.0 * scale;
        let fade = |d: f32| 0.22 * (1.0 - d.max(0.0) / far).clamp(0.0, 1.0).powi(2);
        self.shape([x, y + 3.0 * scale, w, h], far, fade, radius, Rgb(0, 0, 0));
    }

    /// `paint` turns the distance to the edge, negative inside, into an alpha.
    fn shape(&mut self, [x, y, w, h]: Rect, reach: f32, paint: impl Fn(f32) -> f32, radius: f32, c: Rgb) {
        for py in (y - reach) as i32 - 1..=(y + h + reach) as i32 + 1 {
            for px in (x - reach) as i32 - 1..=(x + w + reach) as i32 + 1 {
                let dx = (px as f32 + 0.5 - x - w / 2.0).abs() - w / 2.0 + radius;
                let dy = (py as f32 + 0.5 - y - h / 2.0).abs() - h / 2.0 + radius;
                let d = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
                self.blend(px, py, c, paint(d));
            }
        }
    }

    fn text(&mut self, t: &Text, x: i32, y: i32, c: Rgb) {
        for (i, ink) in t.ink.iter().enumerate() {
            self.blend(x + i as i32 % t.width, y + i as i32 / t.width, c, f32::from(*ink) / 255.0);
        }
    }

    /// The card with its shadow and thin border.
    fn card(&mut self, r @ [x, y, w, h]: Rect, scale: f32, look: &Look) {
        let line = scale.round().max(1.0);
        self.shadow(r, 8.0 * scale, scale);
        self.rounded(r, 8.0 * scale, look.border, 1.0);
        self.rounded([x + line, y + line, w - 2.0 * line, h - 2.0 * line], 8.0 * scale - line, look.back, 1.0);
    }
}

struct Look {
    back: Rgb,
    border: Rgb,
    text: Rgb,
    quiet: Rgb,
}

fn look(dark: bool) -> Look {
    if dark {
        Look { back: Rgb(44, 44, 44), border: Rgb(72, 72, 72), text: Rgb(255, 255, 255), quiet: Rgb(200, 200, 200) }
    } else {
        Look { back: Rgb(249, 249, 249), border: Rgb(214, 214, 214), text: Rgb(27, 27, 27), quiet: Rgb(96, 96, 96) }
    }
}

/// How much of each pixel is text.
struct Text {
    width: i32,
    height: i32,
    ink: Vec<u8>,
}

impl Text {
    fn new(text: &str, size: f32, bold: bool) -> Self {
        let mut chars = wide(text);
        chars.pop();
        let face = wide(if bold { "Segoe UI Semibold" } else { "Segoe UI" });
        let mut out = Self { width: 1, height: 1, ink: vec![] };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let weight = if bold { 600 } else { 400 };
            let (set, precise, clip) = (DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS);
            let font = CreateFontW(-size.round() as i32, 0, 0, 0, weight, 0, 0, 0, set, precise, clip, ANTIALIASED_QUALITY, 0, PCWSTR(face.as_ptr()));
            let old_font = SelectObject(dc, font.into());
            let mut extent = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &chars, &mut extent);
            (out.width, out.height) = (extent.cx.max(1), extent.cy.max(1));
            let info = BITMAPINFO { bmiHeader: screenshot::header(out.width, -out.height, 32), ..Default::default() };
            let mut bits = std::ptr::null_mut();
            if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                let old = SelectObject(dc, bitmap.into());
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0x00FF_FFFF));
                let _ = TextOutW(dc, 0, 0, &chars);
                let _ = GdiFlush();
                // GDI knows no transparency: white on black tells how much of each pixel is text.
                let drawn = std::slice::from_raw_parts(bits.cast::<u32>(), (out.width * out.height) as usize);
                out.ink = drawn.iter().map(|p| (p >> 8) as u8).collect();
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap.into());
            }
            SelectObject(dc, old_font);
            let _ = DeleteObject(font.into());
            let _ = DeleteDC(dc);
        }
        out
    }
}

/// The colour under the pointer, beside it.
struct Card<'a> {
    options: &'a Options,
    layer: Layer,
    canvas: Canvas,
    drawn: Option<(Rgb, f32)>,
    at: Option<(i32, i32)>,
    opened: Instant,
    solid: bool,
}

impl<'a> Card<'a> {
    fn new(options: &'a Options) -> Result<Self> {
        Ok(Self { options, layer: Layer::new()?, canvas: Canvas::new(1, 1), drawn: None, at: None, opened: Instant::now(), solid: false })
    }

    fn show(&mut self, at: (i32, i32), color: Rgb) {
        let (screen, scale) = screen_of(at);
        let changed = self.drawn != Some((color, scale));
        if changed {
            self.canvas = card(self.options, color, scale);
            self.drawn = Some((color, scale));
        }
        if changed || !self.solid || self.at != Some(at) || !self.layer.shown {
            let t = (self.opened.elapsed().as_secs_f32() / 0.25).min(1.0);
            self.solid = t == 1.0;
            let opacity = if t < 0.5 { 4.0 * t.powi(3) } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 };
            self.layer.put(beside(at, (self.canvas.width, self.canvas.height), &screen, scale), &self.canvas, opacity);
            self.at = Some(at);
        }
    }
}

/// Right of and below the pointer, or on the other side where the screen ends.
fn beside((x, y): (i32, i32), (width, height): (i32, i32), screen: &Area, scale: f32) -> (i32, i32) {
    let (dx, dy) = ((5.0 * scale) as i32, (10.0 * scale) as i32);
    let left = if x + dx + width > screen.x + screen.width { x - width - dx } else { x + dx };
    let top = if y + dy + height > screen.y + screen.height { y - height - dy } else { y + dy };
    (left, top)
}

fn card(o: &Options, color: Rgb, scale: f32) -> Canvas {
    let px = |v: f32| (v * scale).round();
    let look = look(o.dark);
    let value = Text::new(&colors::write(color, &o.template, o.turkish), 14.0 * scale, true);
    let name = o.show_name.then(|| Text::new(colors::name(color, o.turkish), 12.0 * scale, false));
    let text = name.as_ref().map_or(value.width, |n| n.width.max(value.width));
    let lines = value.height + name.as_ref().map_or(0, |n| n.height);
    let height = px(50.0).max(lines as f32 + px(12.0));
    let width = px(1.0 + 8.0 + 32.0 + 8.0) + text as f32 + px(12.0);
    let edge = px(16.0);
    let mut c = Canvas::new((width + 2.0 * edge) as i32, (height + 2.0 * edge) as i32);
    c.card([edge, edge, width, height], scale, &look);
    let swatch = [edge + px(9.0), edge + ((height - px(32.0)) / 2.0).round(), px(32.0), px(32.0)];
    c.rounded(swatch, 4.0 * scale, look.border, 1.0);
    c.rounded([swatch[0] + 1.0, swatch[1] + 1.0, swatch[2] - 2.0, swatch[3] - 2.0], 4.0 * scale - 1.0, color, 1.0);
    let (x, y) = ((edge + px(49.0)) as i32, (edge + (height - lines as f32) / 2.0) as i32);
    c.text(&value, x, y, look.text);
    if let Some(n) = &name {
        c.text(n, x, y + value.height, look.quiet);
    }
    c
}

/// Pixels per side of the magnified picture.
const SIDE: i32 = 50;
const LEVELS: i32 = 4;

/// The magnifier. Its picture is taken once, when it opens, and stays where it is.
struct Lens {
    layer: Layer,
    dark: bool,
    level: i32,
    middle: (i32, i32),
    scale: f32,
    picture: Vec<u8>,
    /// Side of the picture on the screen: where the change of size began, when, and what is drawn now.
    from: f32,
    since: Instant,
    side: f32,
    drawn: Option<((i32, i32), f32)>,
}

impl Lens {
    fn new(dark: bool) -> Result<Self> {
        Ok(Self { layer: Layer::new()?, dark, level: 0, middle: (0, 0), scale: 1.0, picture: vec![], from: 0.0, since: Instant::now(), side: 0.0, drawn: None })
    }

    fn turn(&mut self, turn: i32) -> Result<()> {
        let level = (self.level + turn).clamp(0, LEVELS);
        if level == self.level {
            return Ok(());
        }
        if self.level == 0 {
            // Still shrinking away from the last time.
            self.layer.hide();
            let at = pointer();
            self.picture = screenshot::pixels(&Area { x: at.0 - SIDE / 2, y: at.1 - SIDE / 2, width: SIDE, height: SIDE })?;
            (self.middle, self.scale, self.side) = (at, screen_of(at).1, 0.0);
        }
        (self.level, self.from, self.since) = (level, self.side, Instant::now());
        Ok(())
    }

    fn goal(&self) -> f32 {
        if self.level == 0 { 0.0 } else { (SIDE << (self.level - 1)) as f32 * self.scale }
    }

    /// The picture's pixel under this point of the screen.
    fn cell(&self, (x, y): (i32, i32)) -> Option<(i32, i32)> {
        let of = |v: i32, middle: i32| ((v - middle) as f32 / self.side + 0.5) * SIDE as f32;
        let (cx, cy) = (of(x, self.middle.0).floor(), of(y, self.middle.1).floor());
        let inside = |v: f32| (0.0..SIDE as f32).contains(&v);
        (self.side >= 1.0 && inside(cx) && inside(cy)).then_some((cx as i32, cy as i32))
    }

    fn at(&self, (x, y): (i32, i32)) -> Rgb {
        let i = (y * SIDE + x) as usize * 4;
        Rgb(self.picture[i], self.picture[i + 1], self.picture[i + 2])
    }

    fn color(&self, at: (i32, i32)) -> Option<Rgb> {
        self.cell(at).filter(|_| self.level > 0).map(|c| self.at(c))
    }

    /// Next step of the growing or shrinking, and the grid around the pointer. True when it just appeared.
    fn follow(&mut self, pointer: (i32, i32)) -> bool {
        let before = self.layer.shown;
        let (goal, t) = (self.goal(), (self.since.elapsed().as_secs_f32() / 0.2).min(1.0));
        let eased = if goal > self.from { (t * std::f32::consts::FRAC_PI_2).sin() } else { t * t };
        self.side = self.from + (goal - self.from) * eased;
        if self.level == 0 && t == 1.0 {
            if self.layer.shown {
                self.layer.hide();
            }
            self.drawn = None;
        } else if self.drawn != Some((pointer, self.side)) {
            self.drawn = Some((pointer, self.side));
            let c = self.draw(pointer);
            let at = (self.middle.0 - c.width / 2, self.middle.1 - c.height / 2);
            self.layer.put(at, &c, 1.0);
        }
        self.layer.shown && !before
    }

    fn draw(&self, pointer: (i32, i32)) -> Canvas {
        let (scale, side) = (self.scale, self.side);
        // Even, so the middle is a whole pixel. Large enough for the picture, its frame and the shadow.
        let half = (side / 2.0 + 20.0 * scale).ceil() as i32;
        let mut c = Canvas::new(half * 2, half * 2);
        let frame = side + 8.0 * scale;
        let corner = half as f32 - frame / 2.0;
        c.card([corner, corner, frame, frame], scale, &look(self.dark));
        let size = side / SIDE as f32;
        let grid = size >= 4.0 * scale - 0.01;
        let hovered = self.cell(pointer);
        let (left, top) = (self.middle.0 - half, self.middle.1 - half);
        let cells: Vec<Option<i32>> = (0..half * 2).map(|x| self.cell((left + x, self.middle.1)).map(|c| c.0)).collect();
        let thick = (2.0 * scale).round() as i32;
        let reach = side * 0.35;
        for y in 0..c.height {
            let Some(cy) = cells[y as usize] else { continue };
            for x in 0..c.width {
                let Some(cx) = cells[x as usize] else { continue };
                let color = self.at((cx, cy));
                c.pixels[(y * c.width + x) as usize] = 0xFF00_0000 | u32::from(color.0) << 16 | u32::from(color.1) << 8 | u32::from(color.2);
                if !grid {
                    continue;
                }
                let near = |i: i32, cell: i32| cells.get(i as usize).copied().flatten() != Some(cell);
                if hovered == Some((cx, cy)) {
                    if (1..=thick).any(|n| near(x - n, cx) || near(x + n, cx) || near(y - n, cy) || near(y + n, cy)) {
                        c.blend(x, y, against(color), 1.0);
                    }
                } else if near(x - 1, cx) || near(y - 1, cy) {
                    let away = ((left + x - pointer.0) as f32).hypot((top + y - pointer.1) as f32);
                    let fade = 1.0 - away / reach;
                    if fade > 0.05 {
                        c.blend(x, y, against(color), fade * 160.0 / 255.0);
                    }
                }
            }
        }
        c
    }
}

/// Black on light colours, white on dark ones.
fn against(c: Rgb) -> Rgb {
    let light = 0.299 * f32::from(c.0) + 0.587 * f32::from(c.1) + 0.114 * f32::from(c.2) > 140.0;
    if light { Rgb(0, 0, 0) } else { Rgb(255, 255, 255) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_stays_on_the_screen() {
        let screen = Area { x: -1920, y: 0, width: 1920, height: 1080 };
        assert_eq!(beside((-1000, 500), (150, 80), &screen, 1.0), (-995, 510));
        assert_eq!(beside((-10, 1070), (150, 80), &screen, 1.0), (-165, 980));
        assert_eq!(beside((-1000, 500), (150, 80), &screen, 1.5), (-993, 515));
    }

    fn lens(level: i32, scale: f32) -> Lens {
        let mut l = Lens::new(true).unwrap();
        l.picture = (0..SIDE * SIDE).flat_map(|i| [(i % SIDE) as u8, (i / SIDE) as u8, 0, 255]).collect();
        (l.level, l.scale, l.middle) = (level, scale, (1000, 1000));
        l.side = l.goal();
        l
    }

    #[test]
    fn the_magnifier_knows_which_pixel_is_meant() {
        for scale in [1.0, 1.25, 1.5] {
            for level in 1..=LEVELS {
                // The middle is where the pointer was.
                assert_eq!(lens(level, scale).color((1000, 1000)), Some(Rgb(25, 25, 0)));
            }
        }
        let l = lens(4, 1.0);
        assert_eq!(l.color((1000 - 200, 1000 + 199)), Some(Rgb(0, 49, 0)));
        assert_eq!(l.color((1000 + 8, 1000 - 1)), Some(Rgb(26, 24, 0)));
        assert_eq!(l.color((1000 + 200, 1000)), None);
        assert_eq!(lens(0, 1.0).color((1000, 1000)), None);
    }

    #[test]
    fn the_magnifier_draws_the_picture() {
        let c = lens(2, 1.0).draw((0, 0));
        let at = |x: i32, y: i32| c.pixels[((c.height / 2 + y) * c.width + c.width / 2 + x) as usize];
        assert_eq!((at(0, 0), at(-50, 49)), (0xFF19_1900, 0xFF00_3100));
        assert_eq!(c.pixels[0] >> 24, 0);
    }
}
