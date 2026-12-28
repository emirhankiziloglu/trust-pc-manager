//! Sound devices, and which programs play or record right now.

use serde::Serialize;
use std::ffi::c_void;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::core::{GUID, HRESULT, Interface, PCWSTR};

use crate::util::{com, wide};
use crate::{Error, Result};

#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub current: bool,
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    com();
    Ok(unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? })
}

unsafe fn id_of(d: &IMMDevice) -> Result<String> {
    unsafe {
        let p = d.GetId()?;
        let s = p.to_string().map_err(|e| Error::Windows(e.to_string()));
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// Where sound goes now. `None` without a sound device.
pub fn current() -> Option<String> {
    unsafe {
        id_of(
            &enumerator()
                .ok()?
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()?,
        )
        .ok()
    }
}

pub fn devices() -> Result<Vec<Device>> {
    let now = current();
    unsafe {
        let all = enumerator()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        (0..all.GetCount()?)
            .map(|i| {
                let d = all.Item(i)?;
                let id = id_of(&d)?;
                let name = d
                    .OpenPropertyStore(STGM_READ)?
                    .GetValue(&PKEY_Device_FriendlyName)?
                    .to_string();
                Ok(Device {
                    current: now.as_ref() == Some(&id),
                    id,
                    name,
                })
            })
            .collect()
    }
}

/// Windows has no documented way to choose the default device. This is the interface its own sound page uses, the
/// same since Windows 7; the result is read back, so a version where it does not work gives an error and no change.
pub fn set_current(id: &str) -> Result<()> {
    const CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    const SET_DEFAULT_ENDPOINT: usize = 13;
    if !devices()?.iter().any(|d| d.id == id) {
        return Err(Error::NotFound(id.into()));
    }
    unsafe {
        let unknown: windows::core::IUnknown = CoCreateInstance(&CLIENT, None, CLSCTX_ALL)?;
        let mut raw: *mut c_void = std::ptr::null_mut();
        unknown.query(&CONFIG, &mut raw).ok()?;
        // Owns the reference that query() added.
        let config = windows::core::IUnknown::from_raw(raw);
        type Set = unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT;
        let table = *(config.as_raw() as *const *const *const c_void);
        let set: Set = std::mem::transmute(*table.add(SET_DEFAULT_ENDPOINT));
        let text = wide(id);
        for role in [eConsole, eMultimedia] {
            set(config.as_raw(), PCWSTR(text.as_ptr()), role).ok()?;
        }
    }
    if current().as_deref() == Some(id) {
        Ok(())
    } else {
        Err(Error::Windows("sound device".into()))
    }
}

/// Programs with an open sound stream, speakers and microphones alike. Slowing them down would be heard.
pub fn active_pids() -> Vec<u32> {
    let find = || -> Result<Vec<u32>> {
        let mut out = vec![];
        unsafe {
            let all = enumerator()?.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE)?;
            for i in 0..all.GetCount()? {
                let Ok(manager) = all
                    .Item(i)?
                    .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
                else {
                    continue;
                };
                let Ok(list) = manager.GetSessionEnumerator() else {
                    continue;
                };
                for n in 0..list.GetCount()? {
                    let s = list.GetSession(n)?;
                    if s.GetState()? == AudioSessionStateActive
                        && let Ok(pid) = s.cast::<IAudioSessionControl2>()?.GetProcessId()
                    {
                        out.push(pid);
                    }
                }
            }
        }
        Ok(out)
    };
    find().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn unknown_device_is_refused() {
        assert!(super::set_current("no such device").is_err());
        super::active_pids();
    }
}
