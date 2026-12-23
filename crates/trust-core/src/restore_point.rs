use windows::Win32::System::Restore::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::core::{BOOL, s, w};

use crate::{Error, Result};

/// Creates a Windows restore point. Windows itself skips it when one is younger than 24 hours
/// or when System Protection is off; both are reported, not hidden.
pub fn create(description: &str) -> Result<()> {
    type Set = unsafe extern "system" fn(*const RESTOREPOINTINFOW, *mut STATEMGRSTATUS) -> BOOL;
    let mut info = RESTOREPOINTINFOW {
        dwEventType: BEGIN_SYSTEM_CHANGE,
        dwRestorePtType: MODIFY_SETTINGS,
        llSequenceNumber: 0,
        szDescription: [0; 256],
    };
    let mut text = [0u16; 256];
    for (d, s) in text.iter_mut().zip(description.encode_utf16().take(255)) {
        *d = s;
    }
    info.szDescription = text;
    let mut status = STATEMGRSTATUS::default();
    unsafe {
        use windows::Win32::System::Com::*;
        // The restore service calls back into this process over COM.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let lib = LoadLibraryExW(w!("srclient.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let f = GetProcAddress(lib, s!("SRSetRestorePointW")).ok_or_else(|| Error::NotFound("System Restore".into()))?;
        let set: Set = std::mem::transmute(f);
        let ok = set(&info, &mut status).as_bool();
        let (code, sequence) = (status.nStatus.0, status.llSequenceNumber);
        if !ok {
            return Err(match code {
                1058 => Error::NotFound("System Protection is turned off".into()),
                c => std::io::Error::from_raw_os_error(c as i32).into(),
            });
        }
        if sequence == 0 {
            return Err(Error::Windows("a restore point from the last 24 hours already exists".into()));
        }
        let end = RESTOREPOINTINFOW { dwEventType: END_SYSTEM_CHANGE, llSequenceNumber: sequence, ..info };
        let _ = set(&end, &mut status);
    }
    Ok(())
}
