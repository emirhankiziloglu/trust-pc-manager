//! Types text into the window in front, as if it came from the keyboard.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use zeroize::Zeroize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// The window runs as administrator; Windows drops input from normal programs.
    Elevated,
    /// Another window came to the front. The rest was not typed.
    FocusMoved,
    /// Windows did not accept the input.
    Refused,
}

pub enum Step<'a> {
    Text(&'a str),
    Key(VIRTUAL_KEY),
}

/// A window and the process it belonged to: Windows reuses window handles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    window: isize,
    pub pid: u32,
}

impl Target {
    pub fn in_front() -> Self {
        let window = unsafe { GetForegroundWindow() };
        Self { window: window.0 as isize, pid: pid_of(window) }
    }
    fn check(&self) -> Result<(), Stopped> {
        if *self == Self::in_front() { Ok(()) } else { Err(Stopped::FocusMoved) }
    }
}

fn pid_of(window: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

/// Characters per batch: small, so a change of focus is noticed before much is typed into the wrong window.
const BATCH: usize = 8;

pub fn type_into(target: Target, steps: &[Step]) -> Result<(), Stopped> {
    if integrity(target.pid).is_none_or(|level| level > integrity(std::process::id()).unwrap_or(0x2000)) {
        return Err(Stopped::Elevated);
    }
    release_modifiers()?;
    for step in steps {
        match step {
            Step::Text(text) => {
                let mut chars: Vec<char> = text.chars().collect();
                let done = chars.chunks(BATCH).try_for_each(|part| {
                    target.check()?;
                    let mut input: Vec<INPUT> = part.iter().flat_map(|c| character(*c)).collect();
                    let sent = send(&input);
                    input.iter_mut().for_each(|i| *i = INPUT::default());
                    sent
                });
                chars.zeroize();
                done?;
            }
            Step::Key(vk) => {
                target.check()?;
                send(&press(*vk))?;
                // Forms need a moment to move to the next field.
                std::thread::sleep(Duration::from_millis(60));
            }
        }
    }
    Ok(())
}

fn key(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, ..Default::default() } } }
}

fn press(vk: VIRTUAL_KEY) -> [INPUT; 2] {
    let scan = unsafe { MapVirtualKeyW(vk.0.into(), MAPVK_VK_TO_VSC) } as u16;
    [key(vk, scan, KEYBD_EVENT_FLAGS(0)), key(vk, scan, KEYEVENTF_KEYUP)]
}

/// The character itself instead of a key, so the keyboard layout and Caps Lock do not matter.
fn character(c: char) -> Vec<INPUT> {
    let units = c.encode_utf16(&mut [0; 2]).to_vec();
    let events = |flags| units.iter().map(move |u| key(VIRTUAL_KEY(0), *u, KEYEVENTF_UNICODE | flags));
    events(KEYBD_EVENT_FLAGS(0)).zip(events(KEYEVENTF_KEYUP)).flat_map(|(down, up)| [down, up]).collect()
}

fn send(input: &[INPUT]) -> Result<(), Stopped> {
    let sent = unsafe { SendInput(input, size_of::<INPUT>() as i32) };
    if sent as usize == input.len() { Ok(()) } else { Err(Stopped::Refused) }
}

/// One key press that belongs to nobody in particular.
pub(crate) fn tap(vk: VIRTUAL_KEY) {
    let _ = send(&press(vk));
}

/// The shortcut's own Ctrl or Alt is still down. Wait for the user to let go; after a while let go for them.
fn release_modifiers() -> Result<(), Stopped> {
    const ALL: [VIRTUAL_KEY; 8] = [VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];
    let down = || ALL.into_iter().filter(|k| unsafe { GetAsyncKeyState(k.0.into()) } < 0);
    let start = Instant::now();
    while down().next().is_some() {
        if start.elapsed() > Duration::from_millis(1500) {
            tap(VIRTUAL_KEY(0xE8));
            let extended = |k| matches!(k, VK_RCONTROL | VK_RMENU | VK_LWIN | VK_RWIN);
            let ups: Vec<INPUT> = down()
                .map(|k| key(k, 0, if extended(k) { KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY } else { KEYEVENTF_KEYUP }))
                .collect();
            send(&ups)?;
            std::thread::sleep(Duration::from_millis(30));
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// 0x2000 for normal programs, 0x3000 for administrators. `None` when Windows does not tell, as for protected processes.
fn integrity(pid: u32) -> Option<u32> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        let _ = CloseHandle(process);
        opened.ok()?;
        // u64 keeps the buffer aligned for the pointer inside.
        let mut buf = [0u64; 16];
        let mut len = 0;
        let read = GetTokenInformation(token, TokenIntegrityLevel, Some(buf.as_mut_ptr().cast()), size_of_val(&buf) as u32, &mut len);
        let _ = CloseHandle(token);
        read.ok()?;
        let sid = (*buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        (count > 0).then(|| *GetSidSubAuthority(sid, u32::from(count) - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_become_key_events() {
        assert_eq!(character('ş').len(), 2);
        assert_eq!(character('😀').len(), 4); // two UTF-16 units, each down and up
    }

    #[test]
    fn integrity_is_known_for_ourselves_only() {
        assert!(integrity(std::process::id()).is_some_and(|l| l >= 0x1000));
        assert_eq!(integrity(0), None);
    }
}
