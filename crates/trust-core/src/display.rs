//! Resolution, refresh rate, HDR and the main screen.
//!
//! Resolution and refresh rate are set as a temporary mode: it is never stored, so a restart alone brings the
//! user's own mode back. Screens are named by their device path, which stays the same across restarts.

use serde::{Deserialize, Serialize};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::POINTL;
use windows::Win32::Graphics::Gdi::*;
use windows::core::PCWSTR;

use crate::changes::Outcome;
use crate::util::{from_wide, wide};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeChange {
    pub screen: String,
    pub before: Mode,
    pub after: Mode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HdrChange {
    pub screen: String,
    pub before: bool,
    pub after: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Screen {
    pub id: String,
    pub name: String,
    pub primary: bool,
    pub mode: Mode,
    pub modes: Vec<Mode>,
    /// `None`: this screen or connection cannot do HDR.
    pub hdr: Option<bool>,
}

struct Target {
    id: String,
    name: String,
    gdi: String,
    adapter: windows::Win32::Foundation::LUID,
    target: u32,
}

fn header<T>(
    kind: DISPLAYCONFIG_DEVICE_INFO_TYPE,
    adapter: windows::Win32::Foundation::LUID,
    id: u32,
) -> DISPLAYCONFIG_DEVICE_INFO_HEADER {
    DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: kind,
        size: size_of::<T>() as u32,
        adapterId: adapter,
        id,
    }
}

fn targets() -> Vec<Target> {
    unsafe {
        // The setup can change between the two calls.
        for _ in 0..3 {
            let (mut np, mut nm) = (0, 0);
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).is_err() {
                return vec![];
            }
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
            if QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut np,
                paths.as_mut_ptr(),
                &mut nm,
                modes.as_mut_ptr(),
                None,
            )
            .is_err()
            {
                continue;
            }
            paths.truncate(np as usize);
            return paths
                .iter()
                .filter_map(|p| {
                    let mut t = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                        header: header::<DISPLAYCONFIG_TARGET_DEVICE_NAME>(
                            DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                            p.targetInfo.adapterId,
                            p.targetInfo.id,
                        ),
                        ..Default::default()
                    };
                    let mut s = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                        header: header::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>(
                            DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                            p.sourceInfo.adapterId,
                            p.sourceInfo.id,
                        ),
                        ..Default::default()
                    };
                    if DisplayConfigGetDeviceInfo(&mut t.header) != 0
                        || DisplayConfigGetDeviceInfo(&mut s.header) != 0
                    {
                        return None;
                    }
                    let name = from_wide(&t.monitorFriendlyDeviceName);
                    let gdi = from_wide(&s.viewGdiDeviceName);
                    Some(Target {
                        id: from_wide(&t.monitorDevicePath),
                        name: if name.is_empty() {
                            gdi.trim_start_matches(r"\\.\").to_string()
                        } else {
                            name
                        },
                        gdi,
                        adapter: p.targetInfo.adapterId,
                        target: p.targetInfo.id,
                    })
                })
                .collect();
        }
        vec![]
    }
}

fn target(screen: &str) -> Option<Target> {
    targets().into_iter().find(|t| t.id == screen)
}

fn settings(gdi: &str, which: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
    let mut m = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    unsafe { EnumDisplaySettingsW(PCWSTR(wide(gdi).as_ptr()), which, &mut m) }
        .as_bool()
        .then_some(m)
}

fn mode_of(m: &DEVMODEW) -> Mode {
    Mode {
        width: m.dmPelsWidth,
        height: m.dmPelsHeight,
        hz: m.dmDisplayFrequency,
    }
}

fn position(m: &DEVMODEW) -> POINTL {
    unsafe { m.Anonymous1.Anonymous2.dmPosition }
}

pub fn screens() -> Vec<Screen> {
    targets()
        .into_iter()
        .filter_map(|t| {
            let now = settings(&t.gdi, ENUM_CURRENT_SETTINGS)?;
            let mut modes: Vec<Mode> = (0..)
                .map_while(|i| settings(&t.gdi, ENUM_DISPLAY_SETTINGS_MODE(i)))
                .filter(|m| m.dmBitsPerPel == 32)
                .map(|m| mode_of(&m))
                .collect();
            modes.sort_by(|a, b| b.cmp(a));
            modes.dedup();
            let at = position(&now);
            Some(Screen {
                hdr: hdr(&t),
                id: t.id,
                name: t.name,
                primary: (at.x, at.y) == (0, 0),
                mode: mode_of(&now),
                modes,
            })
        })
        .collect()
}

pub fn mode(screen: &str) -> Option<Mode> {
    settings(&target(screen)?.gdi, ENUM_CURRENT_SETTINGS).map(|m| mode_of(&m))
}

fn put(gdi: &str, to: Mode, flags: CDS_TYPE) -> Result<()> {
    let mut m = settings(gdi, ENUM_CURRENT_SETTINGS).ok_or_else(|| Error::NotFound(gdi.into()))?;
    (m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency) = (to.width, to.height, to.hz);
    m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
    match unsafe {
        ChangeDisplaySettingsExW(PCWSTR(wide(gdi).as_ptr()), Some(&m), None, flags, None)
    } {
        DISP_CHANGE_SUCCESSFUL => Ok(()),
        e => Err(Error::Windows(format!(
            "{}x{} {} Hz ({})",
            to.width, to.height, to.hz, e.0
        ))),
    }
}

/// Asks the driver first, then sets, then checks. The caller puts the old mode back when this fails.
pub fn set_mode(c: &ModeChange) -> Result<()> {
    let t = target(&c.screen).ok_or_else(|| Error::NotFound(c.screen.clone()))?;
    put(&t.gdi, c.after, CDS_TEST)?;
    put(&t.gdi, c.after, CDS_FULLSCREEN)?;
    match mode(&c.screen) {
        Some(m) if m == c.after => Ok(()),
        _ => Err(Error::Windows(format!(
            "{} Hz was not accepted",
            c.after.hz
        ))),
    }
}

pub fn restore_mode(c: &ModeChange) -> Result<Outcome> {
    // A screen that is gone has no temporary mode either.
    let Some(t) = target(&c.screen) else {
        return Ok(Outcome::Nothing);
    };
    match mode(&c.screen) {
        Some(m) if m == c.before => Ok(Outcome::Nothing),
        Some(m) if m == c.after => put(&t.gdi, c.before, CDS_FULLSCREEN).map(|_| Outcome::Restored),
        _ => Ok(Outcome::ChangedSince),
    }
}

// Windows 11 24H2 tells HDR and wide colour apart. These are missing from the bindings.
const GET_COLOR_INFO_2: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(15);
const SET_HDR_STATE: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(16);
#[repr(C)]
struct ColorInfo2 {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    bits: u32,
    encoding: u32,
    channel: u32,
    active: u32,
}

fn hdr(t: &Target) -> Option<bool> {
    unsafe {
        let mut new = ColorInfo2 {
            header: header::<ColorInfo2>(GET_COLOR_INFO_2, t.adapter, t.target),
            bits: 0,
            encoding: 0,
            channel: 0,
            active: 0,
        };
        if DisplayConfigGetDeviceInfo(&mut new.header) == 0 {
            return (new.bits >> 4 & 1 == 1).then_some(new.bits >> 5 & 1 == 1);
        }
        let mut old = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO {
            header: header::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>(
                DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                t.adapter,
                t.target,
            ),
            ..Default::default()
        };
        if DisplayConfigGetDeviceInfo(&mut old.header) != 0 {
            return None;
        }
        let bits = old.Anonymous.value;
        (bits & 1 == 1).then_some(bits >> 1 & 1 == 1)
    }
}

pub fn hdr_state(screen: &str) -> Option<bool> {
    hdr(&target(screen)?)
}

pub fn set_hdr(c: &HdrChange, on: bool) -> Result<()> {
    let t = target(&c.screen).ok_or_else(|| Error::NotFound(c.screen.clone()))?;
    let mut p = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE::default();
    p.Anonymous.value = on as u32;
    // Same layout for both packets; the older one also works before 24H2.
    for kind in [
        SET_HDR_STATE,
        DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
    ] {
        p.header = header::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>(kind, t.adapter, t.target);
        if unsafe { DisplayConfigSetDeviceInfo(&p.header) } == 0 {
            return Ok(());
        }
    }
    Err(Error::Windows(format!("HDR: {}", t.name)))
}

pub fn primary() -> Option<String> {
    targets()
        .into_iter()
        .find(|t| {
            settings(&t.gdi, ENUM_CURRENT_SETTINGS)
                .is_some_and(|m| (position(&m).x, position(&m).y) == (0, 0))
        })
        .map(|t| t.id)
}

/// Moves the origin of the desktop to this screen. All other screens keep their place next to it.
pub fn set_primary(screen: &str) -> Result<()> {
    let all = targets();
    let gone = || Error::NotFound(screen.into());
    let main = all.iter().find(|t| t.id == screen).ok_or_else(gone)?;
    let origin = position(&settings(&main.gdi, ENUM_CURRENT_SETTINGS).ok_or_else(gone)?);
    for t in &all {
        let mut m = settings(&t.gdi, ENUM_CURRENT_SETTINGS).ok_or_else(gone)?;
        let at = position(&m);
        m.Anonymous1.Anonymous2.dmPosition = POINTL {
            x: at.x - origin.x,
            y: at.y - origin.y,
        };
        m.dmFields = DM_POSITION;
        let first = if t.id == main.id {
            CDS_SET_PRIMARY
        } else {
            CDS_TYPE(0)
        };
        let r = unsafe {
            ChangeDisplaySettingsExW(
                PCWSTR(wide(&t.gdi).as_ptr()),
                Some(&m),
                None,
                CDS_UPDATEREGISTRY | CDS_NORESET | first,
                None,
            )
        };
        if r != DISP_CHANGE_SUCCESSFUL {
            return Err(Error::Windows(format!("{} ({})", t.name, r.0)));
        }
    }
    unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), None, None, CDS_TYPE(0), None) };
    if primary().as_deref() == Some(screen) {
        Ok(())
    } else {
        Err(Error::Windows(main.name.clone()))
    }
}

/// The screen could run faster at the resolution it has now.
pub fn faster_rate(s: &Screen) -> Option<u32> {
    let best = s
        .modes
        .iter()
        .filter(|m| (m.width, m.height) == (s.mode.width, s.mode.height))
        .map(|m| m.hz)
        .max()?;
    // 59 and 60 are the same rate, rounded differently.
    (best > s.mode.hz + 1).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_screen_is_an_error_to_set_and_nothing_to_restore() {
        let m = Mode {
            width: 1,
            height: 1,
            hz: 1,
        };
        let c = ModeChange {
            screen: "gone".into(),
            before: m,
            after: m,
        };
        assert!(set_mode(&c).is_err());
        assert_eq!(restore_mode(&c).unwrap(), Outcome::Nothing);
        assert!(set_primary("gone").is_err());
        assert_eq!(hdr_state("gone"), None);
    }

    /// Only asks; a build server without a screen has nothing to ask.
    #[test]
    fn impossible_modes_are_refused_before_anything_changes() {
        for s in screens() {
            let c = ModeChange {
                screen: s.id.clone(),
                before: s.mode,
                after: Mode {
                    width: 123,
                    height: 45,
                    hz: 999,
                },
            };
            assert!(set_mode(&c).is_err());
            assert_eq!(mode(&s.id), Some(s.mode));
        }
    }

    #[test]
    fn faster_rate_ignores_rounding() {
        let m = |hz| Mode {
            width: 100,
            height: 100,
            hz,
        };
        let mut s = Screen {
            id: String::new(),
            name: String::new(),
            primary: true,
            mode: m(59),
            modes: vec![m(60)],
            hdr: None,
        };
        assert_eq!(faster_rate(&s), None);
        s.modes.push(m(144));
        assert_eq!(faster_rate(&s), Some(144));
    }
}
