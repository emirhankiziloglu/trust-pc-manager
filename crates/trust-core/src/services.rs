//! Windows services: list, start type, start and stop.

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use windows::Win32::System::Services::*;
use windows::core::{PCWSTR, PWSTR};

use crate::util::{from_wide, system_root, wide};
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartType {
    Boot,
    System,
    Auto,
    AutoDelayed,
    Manual,
    Disabled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Service {
    pub name: String,
    pub display: String,
    pub description: String,
    pub start: StartType,
    pub running: bool,
    pub path: String,
    /// Runs from the Windows folder.
    pub windows: bool,
    /// Windows or its protection depends on it: shown, never changed.
    pub locked: bool,
}

/// Core of Windows and everything that protects it.
const LOCKED: &[&str] = &[
    "windefend", "wdnissvc", "wdfilter", "wdboot", "sense", "securityhealthservice", "wscsvc", "mpssvc", "bfe",
    "webthreatdefsvc", "sgrmbroker", "mdcoresvc", "wuauserv", "usosvc", "waasmedicsvc", "uhssvc", "bits",
    "cryptsvc", "trustedinstaller", "msiserver", "rpcss", "rpceptmapper", "dcomlaunch", "lsm", "samss", "vaultsvc",
    "keyiso", "eventlog", "eventsystem", "schedule", "power", "plugplay", "profsvc", "usermanager", "gpsvc",
    "winmgmt", "brokerinfrastructure", "systemeventsbroker", "coremessagingregistrar", "staterepository",
    "appxsvc", "clipsvc", "licensemanager", "sppsvc", "dhcp", "dnscache", "nsi", "netprofm", "nlasvc", "wcmsvc",
    "wlansvc", "lanmanworkstation", "audiosrv", "audioendpointbuilder", "appidsvc", "applockerfltr", "bdesvc",
    "tokenbroker", "ngcsvc", "ngcctnrsvc", "deviceinstall", "vss", "swprv", "wbiosrvc", "camsvc", "seclogon",
    "appinfo", "devicesassociationbroker", "textinputmanagementservice", "dispbrokerdesktopsvc",
];

pub fn is_locked(name: &str) -> bool {
    // Per-user services carry a suffix: "Name_1a2b3c".
    let base = name.to_lowercase();
    let base = base.split_once('_').map_or(base.as_str(), |(b, _)| b);
    LOCKED.contains(&base)
}

struct Handle(SC_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn manager(access: u32) -> Result<Handle> {
    Ok(Handle(unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), access)? }))
}

fn open(name: &str, access: u32) -> Result<Handle> {
    let m = manager(SC_MANAGER_CONNECT)?;
    Ok(Handle(unsafe { OpenServiceW(m.0, PCWSTR(wide(name).as_ptr()), access)? }))
}

unsafe fn text(p: PWSTR) -> String {
    if p.is_null() { String::new() } else { unsafe { p.to_string() }.unwrap_or_default() }
}

/// Config as (start type, image path, display name).
fn config(h: &Handle) -> Result<(StartType, String, String)> {
    unsafe {
        let mut need = 0;
        let _ = QueryServiceConfigW(h.0, None, 0, &mut need);
        let mut buf = vec![0u64; (need as usize).div_ceil(8).max(1)];
        let cfg = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
        QueryServiceConfigW(h.0, Some(cfg), need, &mut need)?;
        let cfg = &*cfg;
        let start = match cfg.dwStartType {
            SERVICE_BOOT_START => StartType::Boot,
            SERVICE_SYSTEM_START => StartType::System,
            SERVICE_AUTO_START => {
                let mut d = SERVICE_DELAYED_AUTO_START_INFO::default();
                let bytes = std::slice::from_raw_parts_mut(&mut d as *mut _ as *mut u8, size_of_val(&d));
                let ok = QueryServiceConfig2W(h.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, Some(bytes), &mut need);
                if ok.is_ok() && d.fDelayedAutostart.as_bool() { StartType::AutoDelayed } else { StartType::Auto }
            }
            SERVICE_DISABLED => StartType::Disabled,
            _ => StartType::Manual,
        };
        Ok((start, text(cfg.lpBinaryPathName), text(cfg.lpDisplayName)))
    }
}

fn description(h: &Handle) -> String {
    unsafe {
        let mut need = 0;
        let _ = QueryServiceConfig2W(h.0, SERVICE_CONFIG_DESCRIPTION, None, &mut need);
        if need == 0 {
            return String::new();
        }
        let mut buf = vec![0u64; (need as usize).div_ceil(8)];
        let bytes = std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, need as usize);
        if QueryServiceConfig2W(h.0, SERVICE_CONFIG_DESCRIPTION, Some(bytes), &mut need).is_err() {
            return String::new();
        }
        text((*(buf.as_ptr() as *const SERVICE_DESCRIPTIONW)).lpDescription)
    }
}

pub fn list() -> Result<Vec<Service>> {
    let m = manager(SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE)?;
    let win = system_root().display().to_string().to_lowercase();
    let mut out = vec![];
    unsafe {
        let (mut need, mut count, mut resume) = (0u32, 0u32, 0u32);
        let query = |buf: Option<&mut [u8]>, need: &mut u32, count: &mut u32, resume: &mut u32| {
            EnumServicesStatusExW(
                m.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buf,
                need,
                count,
                Some(resume),
                PCWSTR::null(),
            )
        };
        let _ = query(None, &mut need, &mut count, &mut resume);
        let mut buf = vec![0u64; (need as usize + 16384).div_ceil(8)];
        resume = 0;
        let bytes = std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len() * 8);
        query(Some(bytes), &mut need, &mut count, &mut resume)?;
        let items = std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize);
        for s in items {
            let name = text(s.lpServiceName);
            // Some services refuse even a read: leave them out instead of showing guesses.
            let Ok(h) = open(&name, SERVICE_QUERY_CONFIG) else { continue };
            let Ok((start, path, _)) = config(&h) else { continue };
            let p = path.to_lowercase();
            let windows = p.trim_start_matches(['"', '\\', '?']).starts_with(&win)
                || p.starts_with("%systemroot%")
                || p.starts_with(r"\systemroot")
                || p.starts_with("system32");
            out.push(Service {
                locked: is_locked(&name),
                display: text(s.lpDisplayName),
                description: description(&h),
                start,
                running: s.ServiceStatusProcess.dwCurrentState == SERVICE_RUNNING,
                path,
                windows,
                name,
            });
        }
    }
    out.sort_by_key(|s| s.display.to_lowercase());
    Ok(out)
}

pub fn start_type(name: &str) -> Result<StartType> {
    Ok(config(&open(name, SERVICE_QUERY_CONFIG)?)?.0)
}

pub fn exists(name: &str) -> bool {
    open(name, SERVICE_QUERY_STATUS).is_ok()
}

fn state(h: &Handle) -> Result<SERVICE_STATUS_CURRENT_STATE> {
    let mut s = SERVICE_STATUS::default();
    unsafe { QueryServiceStatus(h.0, &mut s)? };
    Ok(s.dwCurrentState)
}

pub fn is_running(name: &str) -> bool {
    open(name, SERVICE_QUERY_STATUS).and_then(|h| state(&h)).is_ok_and(|s| s == SERVICE_RUNNING)
}

fn refuse_locked(name: &str) -> Result<()> {
    if is_locked(name) { Err(Error::Blocked(name.into())) } else { Ok(()) }
}

pub fn set_start_type(name: &str, start: StartType) -> Result<()> {
    refuse_locked(name)?;
    let kind = match start {
        StartType::Auto | StartType::AutoDelayed => SERVICE_AUTO_START,
        StartType::Manual => SERVICE_DEMAND_START,
        StartType::Disabled => SERVICE_DISABLED,
        StartType::Boot | StartType::System => return Err(Error::Invalid("driver start type".into())),
    };
    let h = open(name, SERVICE_CHANGE_CONFIG | SERVICE_QUERY_CONFIG)?;
    let null = PCWSTR::null();
    unsafe {
        ChangeServiceConfigW(
            h.0,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            kind,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            null,
            null,
            None,
            null,
            null,
            null,
            null,
        )?;
        if kind == SERVICE_AUTO_START {
            let d = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: (start == StartType::AutoDelayed).into() };
            ChangeServiceConfig2W(h.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, Some(&d as *const _ as *const _))?;
        }
    }
    Ok(())
}

fn wait_for(h: &Handle, want: SERVICE_STATUS_CURRENT_STATE) -> Result<()> {
    let start = Instant::now();
    while state(h)? != want {
        if start.elapsed() > Duration::from_secs(30) {
            return Err(Error::Windows("the service did not answer in time".into()));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

fn control(name: &str, run: bool) -> Result<()> {
    let h = open(name, SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS)?;
    let want = if run { SERVICE_RUNNING } else { SERVICE_STOPPED };
    if state(&h)? == want {
        return Ok(());
    }
    unsafe {
        if run {
            StartServiceW(h.0, None)?;
        } else {
            let mut s = SERVICE_STATUS::default();
            ControlService(h.0, SERVICE_CONTROL_STOP, &mut s)?;
        }
    }
    wait_for(&h, want)
}

pub fn set_running(name: &str, run: bool) -> Result<()> {
    refuse_locked(name)?;
    control(name, run)
}

/// Stops a service and starts it again on drop. Used by the update-cache rule only,
/// so it may touch the otherwise locked Windows Update service.
pub struct Paused {
    name: Option<String>,
}

impl Paused {
    pub fn new(name: &str) -> Result<Self> {
        if !is_running(name) {
            return Ok(Self { name: None });
        }
        control(name, false)?;
        Ok(Self { name: Some(name.into()) })
    }
}

impl Drop for Paused {
    fn drop(&mut self) {
        if let Some(n) = &self.name {
            let _ = control(n, true);
        }
    }
}

/// Session name of the registered display text, used by the history.
pub fn display_name(name: &str) -> String {
    let (m, n) = (manager(SC_MANAGER_CONNECT), wide(name));
    let Ok(m) = m else { return name.into() };
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    unsafe {
        match GetServiceDisplayNameW(m.0, PCWSTR(n.as_ptr()), Some(PWSTR(buf.as_mut_ptr())), &mut len) {
            Ok(()) => from_wide(&buf),
            Err(_) => name.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_real_services() {
        let l = list().unwrap();
        assert!(l.len() > 50);
        let rpc = l.iter().find(|s| s.name.eq_ignore_ascii_case("RpcSs")).unwrap();
        assert!(rpc.running && rpc.locked && rpc.windows);
    }

    #[test]
    fn protection_and_core_services_are_refused() {
        for n in ["WinDefend", "mpssvc", "wuauserv", "RpcSs", "wscsvc", "EventLog"] {
            assert!(matches!(set_start_type(n, StartType::Disabled), Err(Error::Blocked(_))), "{n}");
            assert!(matches!(set_running(n, false), Err(Error::Blocked(_))), "{n}");
        }
        assert!(!is_locked("Spooler"));
    }
}
