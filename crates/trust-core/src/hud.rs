//! A small line of numbers over the game: a window of our own that lets every click through. Nothing is drawn inside
//! the game. Exclusive full screen hides it, and Windows may add a little delay while it is visible, so it is off
//! unless the user asks for it.

use std::ffi::c_void;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use crate::Result;
use crate::util::wide;

/// Belongs to the thread that made it.
pub struct Hud {
    window: HWND,
    text: String,
}

unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, a, b) }
}

/// A window that is only drawn, never clicked or focused. Belongs to the thread that made it.
pub(crate) fn overlay() -> Result<HWND> {
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: w!("TRustOverlay"),
            ..Default::default()
        };
        // Fails the second time, when the class exists already.
        RegisterClassW(&class);
        let style = WS_EX_LAYERED
            | WS_EX_TRANSPARENT
            | WS_EX_TOPMOST
            | WS_EX_NOACTIVATE
            | WS_EX_TOOLWINDOW;
        let window = CreateWindowExW(
            style,
            w!("TRustOverlay"),
            w!("TRust PC Manager"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(class.hInstance),
            None,
        )?;
        Ok(window)
    }
}

impl Hud {
    pub fn new() -> Result<Self> {
        Ok(Self {
            window: overlay()?,
            text: String::new(),
        })
    }

    /// Call about once a second. Empty text hides it.
    pub fn show(&mut self, text: &str) {
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, Some(self.window), 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            if text == self.text {
                return;
            }
            self.text = text.into();
            if text.is_empty() {
                let _ = ShowWindow(self.window, SW_HIDE);
                return;
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(
                MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY),
                &mut info,
            );
            let area = info.rcMonitor;
            let size = ((area.bottom - area.top) / 60).max(14);
            self.draw(
                text,
                size,
                POINT {
                    x: area.left + size,
                    y: area.top + size,
                },
            );
            let _ = SetWindowPos(
                self.window,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    unsafe fn draw(&self, text: &str, size: i32, at: POINT) {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let face = w!("Segoe UI Semibold");
            let font = CreateFontW(
                -size,
                0,
                0,
                0,
                600,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                face,
            );
            let old_font = SelectObject(dc, font.into());
            let mut chars = wide(text);
            chars.pop();
            let mut box_ = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &chars, &mut box_);
            let pad = size / 2;
            let (width, height) = (box_.cx + pad * 2, box_.cy + pad);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            if let Ok(bitmap) =
                CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                let old = SelectObject(dc, bitmap.into());
                SetBkMode(dc, TRANSPARENT);
                SetTextColor(dc, COLORREF(0x00FF_FFFF));
                let _ = TextOutW(dc, pad, pad / 2, &chars);
                let _ = GdiFlush();
                // GDI knows no transparency: white on black tells how much of each pixel is text.
                for p in std::slice::from_raw_parts_mut(bits as *mut u32, (width * height) as usize)
                {
                    let ink = (*p >> 8) & 0xFF;
                    let alpha = 150 + ink * 105 / 255;
                    *p = alpha << 24 | ink << 16 | ink << 8 | ink;
                }
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                    ..Default::default()
                };
                let (dim, from) = (
                    SIZE {
                        cx: width,
                        cy: height,
                    },
                    POINT::default(),
                );
                let _ = UpdateLayeredWindow(
                    self.window,
                    None,
                    Some(&at),
                    Some(&dim),
                    Some(dc),
                    Some(&from),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(dc, old);
                let _ = DeleteObject(bitmap.into());
            }
            SelectObject(dc, old_font);
            let _ = DeleteObject(font.into());
            let _ = DeleteDC(dc);
        }
    }
}

impl Drop for Hud {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.window) };
    }
}
