//! Live numbers. Everything comes from Windows counters; what cannot be read is left empty.

use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;
use sysinfo::{CpuRefreshKind, Disks, Networks, Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows::Win32::System::Performance::*;
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR};

use crate::util::{from_wide, wide};
use crate::{Error, Result};

#[derive(Debug, Clone, Serialize)]
pub struct Gpu {
    pub name: String,
    pub vram_total: u64,
    pub vram_used: Option<u64>,
    pub usage: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Volume {
    pub mount: String,
    pub label: String,
    pub kind: String,
    pub total: u64,
    pub free: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Sample {
    pub cpu_name: String,
    pub cpu: Option<f64>,
    pub cpu_mhz: u64,
    pub mem_total: u64,
    pub mem_used: u64,
    pub commit_used: u64,
    pub commit_total: u64,
    pub gpus: Vec<Gpu>,
    pub disk_active: Option<f64>,
    pub disk_read: Option<f64>,
    pub disk_write: Option<f64>,
    pub net_down: f64,
    pub net_up: f64,
    pub volumes: Vec<Volume>,
    pub uptime: u64,
    pub processes: usize,
}

/// Performance counters of Windows.
pub(crate) struct Pdh(PDH_HQUERY);

// The query is only used behind `&mut` owners.
unsafe impl Send for Pdh {}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.0) };
    }
}

impl Pdh {
    pub fn new() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        (unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } == 0).then_some(Self(query))
    }

    /// English names work on every Windows language.
    pub fn add(&self, path: &str) -> Option<PDH_HCOUNTER> {
        let mut c = PDH_HCOUNTER::default();
        (unsafe { PdhAddEnglishCounterW(self.0, PCWSTR(wide(path).as_ptr()), 0, &mut c) } == 0)
            .then_some(c)
    }

    pub fn collect(&self) -> bool {
        unsafe { PdhCollectQueryData(self.0) == 0 }
    }

    pub fn one(&self, c: Option<PDH_HCOUNTER>) -> Option<f64> {
        unsafe {
            let mut v = PDH_FMT_COUNTERVALUE::default();
            // PDH_FMT_NOCAP100: a boosting processor runs above 100 % of its base clock.
            let kind = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000);
            (PdhGetFormattedCounterValue(c?, kind, None, &mut v) == 0 && v.CStatus == 0)
                .then_some(v.Anonymous.doubleValue)
        }
    }

    pub fn many(&self, c: Option<PDH_HCOUNTER>) -> Vec<(String, f64)> {
        unsafe {
            let Some(c) = c else { return vec![] };
            let (mut size, mut count) = (0, 0);
            if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, None) != PDH_MORE_DATA {
                return vec![];
            }
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
                return vec![];
            }
            std::slice::from_raw_parts(items, count as usize)
                .iter()
                .filter(|i| i.FmtValue.CStatus == 0)
                .map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue))
                .collect()
        }
    }
}

struct Counters {
    pdh: Pdh,
    gpu: Option<PDH_HCOUNTER>,
    vram: Option<PDH_HCOUNTER>,
    idle: Option<PDH_HCOUNTER>,
    read: Option<PDH_HCOUNTER>,
    write: Option<PDH_HCOUNTER>,
}

unsafe impl Send for Counters {}

impl Counters {
    fn new() -> Option<Self> {
        let pdh = Pdh::new()?;
        let me = Self {
            gpu: pdh.add(r"\GPU Engine(*)\Utilization Percentage"),
            vram: pdh.add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            idle: pdh.add(r"\PhysicalDisk(_Total)\% Idle Time"),
            read: pdh.add(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
            write: pdh.add(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
            pdh,
        };
        me.pdh.collect();
        Some(me)
    }
}

pub(crate) struct Adapter {
    pub name: String,
    pub luid: String,
    pub vram: u64,
}

pub(crate) fn adapters() -> Vec<Adapter> {
    let mut out: Vec<Adapter> = vec![];
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        for i in 0.. {
            let Ok(a) = factory.EnumAdapters1(i) else { break };
            let Ok(d) = a.GetDesc1() else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let luid = format!("luid_0x{:08x}_0x{:08x}", d.AdapterLuid.HighPart, d.AdapterLuid.LowPart);
            if !out.iter().any(|o| o.luid == luid) {
                out.push(Adapter { name: from_wide(&d.Description), luid, vram: d.DedicatedVideoMemory as u64 });
            }
        }
    }
    out
}

/// Load per adapter the way Task Manager shows it: sum per engine, then the busiest engine.
pub(crate) fn gpu_usage(items: &[(String, f64)], luid: &str) -> Option<f64> {
    let mut engines: HashMap<&str, f64> = HashMap::new();
    for (name, v) in items {
        let lower = name.to_lowercase();
        if !lower.contains(luid) {
            continue;
        }
        // pid_12_luid_0x0_0x1_phys_0_eng_3_engtype_3D: everything after the pid names the engine.
        let engine = name.find("luid").map_or(name.as_str(), |i| &name[i..]);
        *engines.entry(engine).or_default() += v;
    }
    engines.values().copied().reduce(f64::max).map(|v| v.clamp(0.0, 100.0))
}

/// Processor time since start as (idle, total), added up over all cores.
///
/// sysinfo is not used for this: when it cannot read its idle counter it reports 100 % load.
pub(crate) fn cpu_times() -> Option<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    let n = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    // Kernel time already contains the idle time.
    Some((n(idle), n(kernel) + n(user)))
}

/// Load between two readings. Empty when no time has passed.
pub(crate) fn cpu_load(before: (u64, u64), now: (u64, u64)) -> Option<f64> {
    let total = now.1.checked_sub(before.1).filter(|t| *t > 0)? as f64;
    let idle = now.0.checked_sub(before.0)? as f64;
    Some((100.0 * (1.0 - idle / total)).clamp(0.0, 100.0))
}

pub struct Monitor {
    cpu: Option<(u64, u64)>,
    sys: System,
    disks: Disks,
    nets: Networks,
    counters: Option<Counters>,
    adapters: Vec<Adapter>,
    last: Instant,
}

impl Default for Monitor {
    fn default() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_list(CpuRefreshKind::nothing().with_frequency());
        let me = Self {
            cpu: cpu_times(),
            sys,
            disks: Disks::new_with_refreshed_list(),
            nets: Networks::new_with_refreshed_list(),
            counters: Counters::new(),
            adapters: adapters(),
            last: Instant::now(),
        };
        // Every load is a difference between two readings, so the first sample needs some time behind it.
        std::thread::sleep(std::time::Duration::from_millis(300));
        me
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Process {
    pub pid: u32,
    /// With the pid this names one process, even after the pid is reused.
    pub started: u64,
    pub name: String,
    pub path: Option<PathBuf>,
    pub cpu: f32,
    pub memory: u64,
    pub locked: bool,
}

impl Monitor {
    pub fn sample(&mut self) -> Sample {
        let times = cpu_times();
        let cpu = self.cpu.zip(times).and_then(|(a, b)| cpu_load(a, b));
        self.cpu = times;
        self.sys.refresh_cpu_frequency();
        self.sys.refresh_memory();
        self.disks.refresh(true);
        self.nets.refresh(true);
        let secs = self.last.elapsed().as_secs_f64().max(0.05);
        self.last = Instant::now();
        let c = self.counters.as_ref().filter(|c| c.pdh.collect());
        let engines = c.map(|c| c.pdh.many(c.gpu)).unwrap_or_default();
        let vram = c.map(|c| c.pdh.many(c.vram)).unwrap_or_default();
        let cpus = self.sys.cpus();
        Sample {
            cpu_name: cpus.first().map(|c| c.brand().trim().to_string()).unwrap_or_default(),
            cpu,
            cpu_mhz: cpus.first().map_or(0, |c| c.frequency()),
            mem_total: self.sys.total_memory(),
            mem_used: self.sys.used_memory(),
            commit_used: self.sys.used_memory() + self.sys.used_swap(),
            commit_total: self.sys.total_memory() + self.sys.total_swap(),
            gpus: self
                .adapters
                .iter()
                .map(|a| Gpu {
                    name: a.name.clone(),
                    vram_total: a.vram,
                    vram_used: vram.iter().find(|(n, _)| n.to_lowercase().contains(&a.luid)).map(|(_, v)| *v as u64),
                    usage: gpu_usage(&engines, &a.luid),
                })
                .collect(),
            disk_active: c
                .and_then(|c| c.pdh.one(c.idle))
                .map(|v| (100.0 - v).clamp(0.0, 100.0)),
            disk_read: c.and_then(|c| c.pdh.one(c.read)),
            disk_write: c.and_then(|c| c.pdh.one(c.write)),
            net_down: self.nets.values().map(|n| n.received()).sum::<u64>() as f64 / secs,
            net_up: self.nets.values().map(|n| n.transmitted()).sum::<u64>() as f64 / secs,
            volumes: volumes(&self.disks),
            uptime: System::uptime(),
            processes: self.sys.processes().len(),
        }
    }

    pub fn processes(&mut self) -> Vec<Process> {
        // Usage is a difference between two readings, so the very first call takes both.
        let first = self.sys.processes().is_empty();
        for again in [first, false] {
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing().with_cpu().with_memory().with_exe(UpdateKind::OnlyIfNotSet),
            );
            if !again {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        let n = self.sys.cpus().len().max(1) as f32;
        let mut out: Vec<Process> = self
            .sys
            .processes()
            .values()
            .map(|p| {
                let name = p.name().to_string_lossy().into_owned();
                Process {
                    pid: p.pid().as_u32(),
                    started: p.start_time(),
                    path: p.exe().map(Into::into),
                    cpu: p.cpu_usage() / n,
                    memory: p.memory(),
                    locked: is_critical(p.pid().as_u32(), &name),
                    name,
                }
            })
            .collect();
        out.sort_by_key(|p| std::cmp::Reverse(p.memory));
        out
    }
}

fn volumes(disks: &Disks) -> Vec<Volume> {
    let mut v: Vec<Volume> = disks
        .iter()
        .map(|d| Volume {
            mount: d.mount_point().display().to_string(),
            label: d.name().to_string_lossy().into_owned(),
            kind: d.kind().to_string(),
            total: d.total_space(),
            free: d.available_space(),
        })
        .collect();
    v.sort_by(|a, b| a.mount.cmp(&b.mount));
    v.dedup_by(|a, b| a.mount == b.mount);
    v
}

pub fn list_volumes() -> Vec<Volume> {
    volumes(&Disks::new_with_refreshed_list())
}

/// (used, total)
pub fn memory() -> (u64, u64) {
    let mut s = System::new();
    s.refresh_memory();
    (s.used_memory(), s.total_memory())
}

/// Ending one of these takes Windows down or signs the user out.
pub fn is_critical(pid: u32, name: &str) -> bool {
    const CRITICAL: &[&str] = &[
        "system", "registry", "memory compression", "secure system", "smss.exe", "csrss.exe", "wininit.exe",
        "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe",
        "msmpeng.exe", "nissrv.exe", "securityhealthservice.exe", "sihost.exe", "ntoskrnl.exe",
    ];
    pid <= 4 || pid == std::process::id() || CRITICAL.contains(&name.to_lowercase().as_str())
}

/// Ends exactly the process that was shown. `started` guards against a reused pid.
pub fn end_process(pid: u32, started: u64) -> Result<String> {
    let mut s = System::new();
    let id = Pid::from_u32(pid);
    s.refresh_processes_specifics(ProcessesToUpdate::Some(&[id]), true, ProcessRefreshKind::nothing());
    let p = s.process(id).filter(|p| p.start_time() == started).ok_or_else(|| Error::NotFound(pid.to_string()))?;
    let name = p.name().to_string_lossy().into_owned();
    if is_critical(pid, &name) {
        return Err(Error::Blocked(name));
    }
    if p.kill() { Ok(name) } else { Err(Error::NeedsAdmin) }
}

/// Whether this very program file runs right now.
pub fn is_running(exe: &std::path::Path) -> bool {
    let want = exe.to_string_lossy().to_lowercase();
    let mut s = System::new();
    s.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    s.processes().values().any(|p| {
        p.exe()
            .is_some_and(|e| e.to_string_lossy().to_lowercase() == want)
    })
}

/// Program files behind these names that run right now and may be closed.
pub fn find_programs(names: &[String]) -> Vec<PathBuf> {
    if names.is_empty() {
        return vec![];
    }
    let mut v: Vec<PathBuf> = closable(names).into_iter().map(|t| t.1).collect();
    v.sort();
    v.dedup();
    v
}

fn closable(names: &[String]) -> Vec<(u32, PathBuf)> {
    let wanted: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let mut s = System::new();
    s.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    s.processes()
        .values()
        .filter(|p| {
            let n = p.name().to_string_lossy().to_lowercase();
            wanted.contains(&n) && !is_critical(p.pid().as_u32(), &n) && n != "explorer.exe"
        })
        .filter_map(|p| Some((p.pid().as_u32(), p.exe()?.to_path_buf())))
        .collect()
}

/// Asks programs to close, like clicking X. Unsaved work can still hold them open; nothing is killed.
/// Returns the programs that really closed.
pub fn close_programs(names: &[String]) -> Vec<PathBuf> {
    if names.is_empty() {
        return vec![];
    }
    let find = || closable(names);
    let mut targets = find();
    if targets.is_empty() {
        return vec![];
    }
    unsafe extern "system" fn close(hwnd: HWND, pids: LPARAM) -> BOOL {
        unsafe {
            let pids = &*(pids.0 as *const Vec<u32>);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pids.contains(&pid) && IsWindowVisible(hwnd).as_bool() {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        true.into()
    }
    let pids: Vec<u32> = targets.iter().map(|t| t.0).collect();
    unsafe {
        let _ = EnumWindows(Some(close), LPARAM(&pids as *const _ as isize));
    }
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(300));
        if find().is_empty() {
            break;
        }
    }
    let left: Vec<PathBuf> = find().into_iter().map(|t| t.1).collect();
    targets.retain(|t| !left.contains(&t.1));
    let mut exes: Vec<PathBuf> = targets.into_iter().map(|t| t.1).collect();
    exes.sort();
    exes.dedup();
    exes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_usage_is_the_busiest_engine() {
        let items = vec![
            ("pid_1_luid_0x00000000_0x0000AbCd_phys_0_eng_0_engtype_3D".to_string(), 30.0),
            ("pid_2_luid_0x00000000_0x0000AbCd_phys_0_eng_0_engtype_3D".to_string(), 25.0),
            ("pid_1_luid_0x00000000_0x0000AbCd_phys_0_eng_5_engtype_Copy".to_string(), 40.0),
            ("pid_1_luid_0x00000000_0x00001111_phys_0_eng_0_engtype_3D".to_string(), 99.0),
        ];
        assert_eq!(gpu_usage(&items, "luid_0x00000000_0x0000abcd"), Some(55.0));
        assert_eq!(gpu_usage(&items, "luid_0x00000000_0x00009999"), None);
    }

    #[test]
    fn cpu_load_is_the_share_that_was_not_idle() {
        assert_eq!(cpu_load((100, 200), (175, 300)), Some(25.0));
        assert_eq!(cpu_load((100, 200), (100, 300)), Some(100.0));
        assert_eq!(cpu_load((100, 200), (200, 300)), Some(0.0));
        assert_eq!(cpu_load((100, 200), (100, 200)), None);
    }

    #[test]
    fn real_sample_is_plausible() {
        let mut m = Monitor::default();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let s = m.sample();
        assert!(s.mem_used > 0 && s.mem_used < s.mem_total);
        assert!((0.0..=100.0).contains(&s.cpu.unwrap()));
        assert!(s.volumes.iter().any(|v| v.total > 0 && v.free <= v.total));
        assert!(m.processes().iter().any(|p| p.pid == std::process::id() && p.locked));
    }

    #[test]
    fn critical_and_reused_pids_are_refused() {
        assert!(is_critical(999, "LSASS.exe") && is_critical(4, "System"));
        assert!(end_process(std::process::id(), 1).is_err());
    }
}
