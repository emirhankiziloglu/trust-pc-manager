//! Global shortcuts. Windows itself watches the keys (`RegisterHotKey`), so no keyboard hook sees what is typed.

use std::sync::mpsc::{Receiver, Sender, channel};

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Windows virtual key code.
    pub vk: u16,
}

impl Shortcut {
    /// A shortcut is taken away from every other program, so it must not be something people type or use all the time.
    pub fn check(&self) -> Result<()> {
        // Space, page and arrow keys, Insert, Delete, digits, letters, number pad: the same key on every keyboard layout.
        let named = matches!(self.vk, 0x20..=0x28 | 0x2D | 0x2E | 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x6F);
        // Pause, Print Screen and the F keys type nothing.
        let function = matches!(self.vk, 0x13 | 0x2C | 0x70..=0x87);
        let held = [self.ctrl, self.alt, self.shift, self.win].into_iter().filter(|on| *on).count();
        if !(function || named && held >= 2) {
            return Err(Error::ShortcutWeak);
        }
        self.character().map_or(Ok(()), |c| Err(Error::ShortcutTypes(c)))
    }

    /// What the keys type on one of the installed layouts. AltGr is Ctrl+Alt, so on a Turkish keyboard Ctrl+Alt+Q is "@".
    fn character(&self) -> Option<String> {
        // Alt without Ctrl opens menus and types nothing, whatever `ToUnicodeEx` says.
        if self.win || self.alt && !self.ctrl {
            return None;
        }
        let mut layouts = [HKL::default(); 32];
        let n = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) }.max(0) as usize;
        let mut keys = [0u8; 256];
        for (on, vk) in [(self.ctrl, VK_CONTROL), (self.alt, VK_MENU), (self.shift, VK_SHIFT)] {
            keys[vk.0 as usize] = if on { 0x80 } else { 0 };
        }
        layouts[..n].iter().find_map(|&layout| {
            let mut out = [0u16; 8];
            // Flag 4: leave the keyboard state (half-typed accents) alone.
            let len = unsafe {
                let scan = MapVirtualKeyExW(self.vk.into(), MAPVK_VK_TO_VSC, Some(layout));
                ToUnicodeEx(self.vk.into(), scan, &keys, &mut out, 4, Some(layout))
            };
            // Negative means an accent that waits for the next letter.
            let text = String::from_utf16_lossy(&out[..(len.unsigned_abs() as usize).min(8)]);
            (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
        })
    }

    fn modifiers(&self) -> HOT_KEY_MODIFIERS {
        [(self.ctrl, MOD_CONTROL), (self.alt, MOD_ALT), (self.shift, MOD_SHIFT), (self.win, MOD_WIN)]
            .into_iter()
            .filter(|(on, _)| *on)
            .fold(MOD_NOREPEAT, |all, (_, m)| all | m)
    }
}

type Request = (Vec<(String, Shortcut)>, Sender<Vec<String>>);

/// The thread Windows reports the presses to.
pub struct Hotkeys {
    thread: u32,
    requests: Sender<Request>,
}

impl Hotkeys {
    /// `pressed` gets the name of the shortcut and must return quickly.
    pub fn start(pressed: impl Fn(&str) + Send + 'static) -> Self {
        let (requests, inbox) = channel();
        let (ready, started) = channel();
        std::thread::spawn(move || {
            unsafe {
                // Creates the message queue, so nothing posted to this thread gets lost.
                let _ = PeekMessageW(&mut MSG::default(), None, WM_USER, WM_USER, PM_NOREMOVE);
                let _ = ready.send(GetCurrentThreadId());
            }
            listen(&inbox, pressed);
        });
        Self { thread: started.recv().unwrap_or(0), requests }
    }

    /// Replaces all shortcuts. Returns the names of those another program already holds.
    pub fn set(&self, shortcuts: Vec<(String, Shortcut)>) -> Vec<String> {
        let (reply, refused) = channel();
        if self.requests.send((shortcuts, reply)).is_ok() {
            let _ = unsafe { PostThreadMessageW(self.thread, WM_APP, WPARAM(0), LPARAM(0)) };
        }
        refused.recv().unwrap_or_default()
    }
}

fn listen(inbox: &Receiver<Request>, pressed: impl Fn(&str)) {
    let mut current: Vec<(String, Shortcut)> = vec![];
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        match msg.message {
            WM_HOTKEY => {
                let Some((name, s)) = current.get(msg.wParam.0) else { continue };
                if s.alt || s.win {
                    // Without another key in between, letting go of Alt or Win would open a menu.
                    crate::typing::tap(VIRTUAL_KEY(0xE8));
                }
                pressed(name);
            }
            WM_APP => {
                while let Ok((next, reply)) = inbox.try_recv() {
                    let mut refused = vec![];
                    unsafe {
                        for i in 0..current.len() {
                            let _ = UnregisterHotKey(None, i as i32);
                        }
                        for (i, (name, s)) in next.iter().enumerate() {
                            if RegisterHotKey(None, i as i32, s.modifiers(), s.vk.into()).is_err() {
                                refused.push(name.clone());
                            }
                        }
                    }
                    current = next;
                    let _ = reply.send(refused);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(ctrl: bool, alt: bool, shift: bool, vk: u16) -> Shortcut {
        Shortcut { ctrl, alt, shift, win: false, vk }
    }

    #[test]
    fn everyday_keys_are_refused() {
        assert_eq!(keys(true, false, false, 0x43).check(), Err(Error::ShortcutWeak)); // Ctrl+C
        assert_eq!(keys(false, false, false, 0x41).check(), Err(Error::ShortcutWeak)); // A
        assert_eq!(keys(true, true, false, 0xBA).check(), Err(Error::ShortcutWeak)); // differs per layout
        assert!(keys(true, false, true, 0x31).check().is_ok()); // Ctrl+Shift+1
        assert!(keys(false, true, true, 0x5A).check().is_ok()); // Alt+Shift+Z
        assert!(keys(false, false, false, 0x78).check().is_ok()); // F9
        assert!(keys(false, false, false, 0x2C).check().is_ok()); // Print Screen
    }

    #[test]
    fn a_shortcut_can_be_held_only_once() {
        let (a, b) = (Hotkeys::start(|_| {}), Hotkeys::start(|_| {}));
        let s = keys(true, true, true, 0x87); // Ctrl+Alt+Shift+F24
        assert!(a.set(vec![("a".into(), s)]).is_empty());
        assert_eq!(b.set(vec![("b".into(), s)]), ["b"]);
        assert!(a.set(vec![]).is_empty());
        assert!(b.set(vec![("b".into(), s)]).is_empty());
    }
}
