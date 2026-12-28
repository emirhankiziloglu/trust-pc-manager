//! Power plan and the Windows 11 "power mode" slider.

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Power::{GetSystemPowerStatus, PowerGetActiveScheme, PowerSetActiveScheme, SYSTEM_POWER_STATUS};
use windows::core::{GUID, s, w};

use crate::{Error, Result};

const BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const MODE_BEST: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);
const MODE_EFFICIENT: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);

/// Plan and mode as they were, to put back later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerState {
    /// GUIDs as hex text: serde cannot read a 128-bit number back inside a tagged enum (the history).
    plan: String,
    mode: Option<String>,
}

fn to_text(g: GUID) -> String {
    format!("{:032x}", g.to_u128())
}

fn from_text(s: &str) -> Result<GUID> {
    u128::from_str_radix(s, 16).map(GUID::from_u128).map_err(|_| Error::Invalid("power plan id".into()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    BestPerformance,
    BestEfficiency,
}

fn plan() -> Result<GUID> {
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        PowerGetActiveScheme(None, &mut p).ok()?;
        let g = *p;
        LocalFree(Some(HLOCAL(p as *mut _)));
        Ok(g)
    }
}

fn set_plan(g: GUID) -> Result<()> {
    unsafe { PowerSetActiveScheme(None, Some(&g)).ok()? };
    Ok(())
}

// The slider functions are exported by powrprof.dll but missing from the SDK headers, so they are
// looked up at run time and simply not used when a Windows version lacks them.
fn mode() -> Option<GUID> {
    type Get = unsafe extern "system" fn(*mut GUID) -> u32;
    unsafe {
        let lib = LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        // The user's own choice; the effective mode can differ for a while, for example under battery saver.
        [
            s!("PowerGetActualOverlayScheme"),
            s!("PowerGetEffectiveOverlayScheme"),
        ]
        .into_iter()
        .find_map(|name| {
            let f: Get = std::mem::transmute(GetProcAddress(lib, name)?);
            let mut g = GUID::zeroed();
            (f(&mut g) == 0).then_some(g)
        })
    }
}

fn set_mode(g: GUID) -> Result<()> {
    type Set = unsafe extern "system" fn(GUID) -> u32;
    unsafe {
        let lib = LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let f = GetProcAddress(lib, s!("PowerSetActiveOverlayScheme"))
            .ok_or_else(|| Error::NotFound("power mode".into()))?;
        let f: Set = std::mem::transmute(f);
        match f(g) {
            0 => Ok(()),
            e => Err(std::io::Error::from_raw_os_error(e as i32).into()),
        }
    }
}

/// The active plan, as text that can be stored.
pub fn plan_id() -> Result<String> {
    plan().map(to_text)
}
pub fn set_plan_id(id: &str) -> Result<()> {
    set_plan(from_text(id)?)
}
/// The power mode the user chose. `None` when this Windows version has no such slider.
pub fn mode_id() -> Option<String> {
    mode().map(to_text)
}
pub fn set_mode_id(id: &str) -> Result<()> {
    set_mode(from_text(id)?)
}

/// What has to change for `to`: a new plan and a new mode, each only when needed. A plan the user picked on purpose
/// (High performance, a vendor plan) is left alone when performance is asked for.
pub fn wanted(to: Mode) -> Result<(Option<String>, Option<String>)> {
    let plan = plan()?;
    Ok(match to {
        Mode::BestPerformance => (None, (plan == BALANCED).then(|| to_text(MODE_BEST))),
        Mode::BestEfficiency => (
            (plan != BALANCED).then(|| to_text(BALANCED)),
            Some(to_text(MODE_EFFICIENT)),
        ),
    })
}

/// For profiles that an older version switched on.
pub fn restore(s: &PowerState) -> Result<()> {
    set_plan(from_text(&s.plan)?)?;
    match &s.mode {
        Some(m) => set_mode(from_text(m)?),
        None => Ok(()),
    }
}

/// `None` on a desktop without a battery.
pub fn on_battery() -> Option<bool> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    let no_battery = s.BatteryFlag & 128 != 0 || s.BatteryFlag == 255;
    (!no_battery).then_some(s.ACLineStatus == 0)
}

#[cfg(test)]
pub mod tests {
    #[test]
    fn reads_the_active_plan() {
        let g = super::plan().unwrap();
        assert_ne!(g.to_u128(), 0);
        assert_eq!(super::from_text(&super::to_text(g)).unwrap(), g);
    }

    pub fn sample() -> super::PowerState {
        super::PowerState { plan: super::to_text(super::BALANCED), mode: Some(super::to_text(super::MODE_BEST)) }
    }
}
