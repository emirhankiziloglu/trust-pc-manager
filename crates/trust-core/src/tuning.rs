//! How much of the PC a background program may take: priority, EcoQoS, memory and disk priority, processor choice.
//!
//! Only ever makes background programs smaller. The game itself is not touched, and nothing is set to realtime.

use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, NTSTATUS, STILL_ACTIVE};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::core::{PCSTR, PWSTR, s, w};

use crate::changes::Outcome;
use crate::{Error, Result, monitor};

/// One process, also after its number is given to another one.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProcessId {
    pub pid: u32,
    /// Creation time as Windows keeps it.
    pub created: u64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Level {
    pub priority: u32,
    /// (which switches are ours to set, their state), as in `PROCESS_POWER_THROTTLING_STATE`.
    pub eco: (u32, u32),
    pub memory: u32,
    /// `None` when this Windows version does not tell.
    pub io: Option<u32>,
    /// Empty: every processor.
    pub cpu_sets: Vec<u32>,
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn open(pid: u32, rights: PROCESS_ACCESS_RIGHTS) -> Result<Handle> {
    match unsafe { OpenProcess(rights | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(h) => Ok(Handle(h)),
        // "Invalid parameter": no such process.
        Err(e) if e.code().0 as u32 == 0x8007_0057 => Err(Error::NotFound(pid.to_string())),
        Err(e) => Err(e.into()),
    }
}

fn created(h: &Handle) -> Result<u64> {
    let mut t = [FILETIME::default(); 4];
    let [a, b, c, d] = &mut t;
    unsafe { GetProcessTimes(h.0, a, b, c, d)? };
    Ok((t[0].dwHighDateTime as u64) << 32 | t[0].dwLowDateTime as u64)
}

fn path(h: &Handle) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .ok()?
    };
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// The process and its program file.
pub fn identify(pid: u32) -> Result<(ProcessId, std::path::PathBuf)> {
    let h = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let path = std::path::PathBuf::from(path(&h).ok_or_else(|| Error::NotFound(pid.to_string()))?);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((
        ProcessId {
            pid,
            created: created(&h)?,
            name,
        },
        path,
    ))
}

/// Opens exactly this process. A number that now belongs to another process counts as gone.
fn open_exact(p: &ProcessId, rights: PROCESS_ACCESS_RIGHTS) -> Result<Handle> {
    let h = open(p.pid, rights)?;
    let mut code = 0;
    unsafe { GetExitCodeProcess(h.0, &mut code)? };
    if created(&h)? != p.created || code != STILL_ACTIVE.0 as u32 {
        return Err(Error::NotFound(p.name.clone()));
    }
    Ok(h)
}

pub fn is_alive(p: &ProcessId) -> bool {
    open_exact(p, PROCESS_QUERY_LIMITED_INFORMATION).is_ok()
}

/// Waits until the process ends. `false` when it is still there after `ms`, or cannot be waited for.
pub fn wait_end(p: &ProcessId, ms: u32) -> bool {
    match open_exact(p, PROCESS_SYNCHRONIZE) {
        Ok(h) => unsafe { WaitForSingleObject(h.0, ms).0 == 0 },
        Err(Error::NotFound(_)) => true,
        Err(_) => {
            std::thread::sleep(std::time::Duration::from_millis(ms as u64));
            !is_alive(p)
        }
    }
}

fn ntdll<F: Copy>(name: PCSTR) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("ntdll.dll")).ok()?, name)?;
        Some(std::mem::transmute_copy(&f))
    }
}

const IO_PRIORITY: u32 = 33;
type SetInfo = unsafe extern "system" fn(HANDLE, u32, *const c_void, u32) -> NTSTATUS;
type GetInfo = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> NTSTATUS;
type OnProcess = unsafe extern "system" fn(HANDLE) -> NTSTATUS;

fn io(h: &Handle) -> Option<u32> {
    let f: GetInfo = ntdll(s!("NtQueryInformationProcess"))?;
    let (mut v, mut n) = (0u32, 0);
    unsafe { f(h.0, IO_PRIORITY, &mut v as *mut _ as _, 4, &mut n) }
        .is_ok()
        .then_some(v)
}

fn set_io(h: &Handle, v: u32) -> Result<()> {
    let f: SetInfo = ntdll(s!("NtSetInformationProcess"))
        .ok_or_else(|| Error::NotFound("disk priority".into()))?;
    Ok(unsafe { f(h.0, IO_PRIORITY, &v as *const _ as _, 4) }.ok()?)
}

fn cpu_sets(h: &Handle) -> Vec<u32> {
    let mut n = 0;
    unsafe {
        let _ = GetProcessDefaultCpuSets(h.0, None, &mut n);
        let mut ids = vec![0; n as usize];
        if n == 0 || !GetProcessDefaultCpuSets(h.0, Some(&mut ids), &mut n).as_bool() {
            return vec![];
        }
        ids
    }
}

const QUERY: PROCESS_ACCESS_RIGHTS = PROCESS_QUERY_INFORMATION;
const SET: PROCESS_ACCESS_RIGHTS =
    PROCESS_ACCESS_RIGHTS(PROCESS_QUERY_INFORMATION.0 | PROCESS_SET_INFORMATION.0);

fn read(h: &Handle) -> Result<Level> {
    unsafe {
        let priority = GetPriorityClass(h.0);
        if priority == 0 {
            return Err(windows::core::Error::from_thread().into());
        }
        let mut memory = MEMORY_PRIORITY_INFORMATION::default();
        GetProcessInformation(
            h.0,
            ProcessMemoryPriority,
            &mut memory as *mut _ as _,
            size_of_val(&memory) as u32,
        )?;
        let mut eco = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ..Default::default()
        };
        GetProcessInformation(
            h.0,
            ProcessPowerThrottling,
            &mut eco as *mut _ as _,
            size_of_val(&eco) as u32,
        )?;
        Ok(Level {
            priority,
            eco: (eco.ControlMask, eco.StateMask),
            memory: memory.MemoryPriority.0,
            io: io(h),
            cpu_sets: cpu_sets(h),
        })
    }
}

pub fn level(p: &ProcessId) -> Result<Level> {
    read(&open_exact(p, QUERY)?)
}

/// Only what differs is written.
fn write(h: &Handle, now: &Level, to: &Level) -> Result<()> {
    unsafe {
        if to.priority != now.priority {
            SetPriorityClass(h.0, PROCESS_CREATION_FLAGS(to.priority))?;
        }
        if to.memory != now.memory {
            let m = MEMORY_PRIORITY_INFORMATION {
                MemoryPriority: MEMORY_PRIORITY(to.memory),
            };
            SetProcessInformation(
                h.0,
                ProcessMemoryPriority,
                &m as *const _ as _,
                size_of_val(&m) as u32,
            )?;
        }
        if to.eco != now.eco {
            let e = PROCESS_POWER_THROTTLING_STATE {
                Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
                ControlMask: to.eco.0,
                StateMask: to.eco.1,
            };
            SetProcessInformation(
                h.0,
                ProcessPowerThrottling,
                &e as *const _ as _,
                size_of_val(&e) as u32,
            )?;
        }
        if let Some(v) = to.io.filter(|_| to.io != now.io) {
            set_io(h, v)?;
        }
        if to.cpu_sets != now.cpu_sets
            && !SetProcessDefaultCpuSets(h.0, (!to.cpu_sets.is_empty()).then_some(&to.cpu_sets))
                .as_bool()
        {
            return Err(windows::core::Error::from_thread().into());
        }
    }
    Ok(())
}

pub fn set_level(p: &ProcessId, to: &Level) -> Result<()> {
    if monitor::is_critical(p.pid, &p.name) {
        return Err(Error::Blocked(p.name.clone()));
    }
    let h = open_exact(p, SET)?;
    write(&h, &read(&h)?, to)
}

/// Each part is judged by itself: when the user changed only the priority, the rest still goes back.
pub fn restore_level(p: &ProcessId, now: &Level, before: &Level, after: &Level) -> Result<Outcome> {
    let mut to = now.clone();
    let mut foreign = false;
    macro_rules! part {
        ($($f:ident),*) => {$(
            if now.$f == after.$f { to.$f = before.$f.clone() } else if now.$f != before.$f { foreign = true }
        )*};
    }
    part!(priority, eco, memory, io, cpu_sets);
    let changed = to != *now;
    if changed {
        write(&open_exact(p, SET)?, now, &to)?;
    }
    Ok(match (foreign, changed) {
        (true, _) => Outcome::ChangedSince,
        (_, true) => Outcome::Restored,
        _ => Outcome::Nothing,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quiet {
    /// Below normal priority.
    pub priority: bool,
    /// EcoQoS: Windows runs it at an efficient clock speed, on efficient cores where there are any.
    pub eco: bool,
    pub memory: bool,
    pub disk: bool,
    /// Keep it off the cores games like best. Only on processors with two kinds of cores.
    pub cores: bool,
}

impl Default for Quiet {
    fn default() -> Self {
        Self {
            priority: true,
            eco: true,
            memory: true,
            disk: true,
            cores: false,
        }
    }
}

/// The quiet version of a level. Never raises anything the program already has lower.
pub fn quiet(l: &Level, q: Quiet) -> Level {
    let rank = |p: u32| [IDLE_PRIORITY_CLASS.0, BELOW_NORMAL_PRIORITY_CLASS.0].contains(&p);
    let speed = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
    Level {
        priority: if q.priority && !rank(l.priority) {
            BELOW_NORMAL_PRIORITY_CLASS.0
        } else {
            l.priority
        },
        eco: if q.eco {
            (l.eco.0 | speed, l.eco.1 | speed)
        } else {
            l.eco
        },
        memory: if q.memory {
            l.memory.min(MEMORY_PRIORITY_LOW.0)
        } else {
            l.memory
        },
        io: if q.disk { l.io.map(|v| v.min(1)) } else { l.io },
        cpu_sets: if q.cores && l.cpu_sets.is_empty() {
            background_cores(&cores())
        } else {
            l.cpu_sets.clone()
        },
    }
}

fn nt_call(p: &ProcessId, name: PCSTR) -> Result<()> {
    if monitor::is_critical(p.pid, &p.name) {
        return Err(Error::Blocked(p.name.clone()));
    }
    let f: OnProcess = ntdll(name).ok_or_else(|| Error::NotFound(p.name.clone()))?;
    let h = open_exact(p, PROCESS_SUSPEND_RESUME)?;
    Ok(unsafe { f(h.0) }.ok()?)
}

pub fn suspend(p: &ProcessId) -> Result<()> {
    nt_call(p, s!("NtSuspendProcess"))
}

/// Harmless on a process that is not suspended.
pub fn resume(p: &ProcessId) -> Result<()> {
    nt_call(p, s!("NtResumeProcess"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Core {
    /// Id of the logical processor as a CPU set.
    pub set: u32,
    pub core: u8,
    /// Higher is faster. All the same on a processor with one kind of core.
    pub class: u8,
    /// Which last-level cache it shares, and how big that is.
    pub cache: u8,
    pub cache_bytes: u64,
}

pub fn cores() -> Vec<Core> {
    let caches = l3_caches();
    let mut out = vec![];
    unsafe {
        let mut len = 0;
        let _ = GetSystemCpuSetInformation(None, 0, &mut len, None, None);
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        if !GetSystemCpuSetInformation(Some(buf.as_mut_ptr() as _), len, &mut len, None, None)
            .as_bool()
        {
            return out;
        }
        let (base, mut at) = (buf.as_ptr() as *const u8, 0);
        while at + size_of::<SYSTEM_CPU_SET_INFORMATION>() <= len as usize {
            let e = &*(base.add(at) as *const SYSTEM_CPU_SET_INFORMATION);
            if e.Type == CpuSetInformation {
                let c = e.Anonymous.CpuSet;
                let bytes = caches
                    .iter()
                    .find(|(g, mask, _)| *g == c.Group && mask >> c.LogicalProcessorIndex & 1 == 1)
                    .map_or(0, |x| x.2);
                out.push(Core {
                    set: c.Id,
                    core: c.CoreIndex,
                    class: c.EfficiencyClass,
                    cache: c.LastLevelCacheIndex,
                    cache_bytes: bytes,
                });
            }
            at += (e.Size as usize).max(8);
        }
    }
    out
}

/// (processor group, processors, bytes)
fn l3_caches() -> Vec<(u16, usize, u64)> {
    let mut out = vec![];
    unsafe {
        let mut len = 0;
        let _ = GetLogicalProcessorInformationEx(RelationCache, None, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        if GetLogicalProcessorInformationEx(RelationCache, Some(buf.as_mut_ptr() as _), &mut len)
            .is_err()
        {
            return out;
        }
        let (base, mut at) = (buf.as_ptr() as *const u8, 0);
        while at < len as usize {
            let e = &*(base.add(at) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX);
            let c = e.Anonymous.Cache;
            if c.Level == 3 {
                let m = c.Anonymous.GroupMask;
                out.push((m.Group, m.Mask, c.CacheSize as u64));
            }
            at += (e.Size as usize).max(8);
        }
    }
    out
}

/// Where background programs are out of the way: the efficient cores, or the half without the big game cache.
/// Empty when all cores are alike, because then moving programs around only makes them wait for each other.
pub fn background_cores(all: &[Core]) -> Vec<u32> {
    let pick = |f: &dyn Fn(&Core) -> bool| {
        all.iter()
            .filter(|c| f(c))
            .map(|c| c.set)
            .collect::<Vec<_>>()
    };
    let (Some(slow), Some(fast)) = (
        all.iter().map(|c| c.class).min(),
        all.iter().map(|c| c.class).max(),
    ) else {
        return vec![];
    };
    if slow != fast {
        return pick(&|c| c.class == slow);
    }
    let (small, big) = (
        all.iter().map(|c| c.cache_bytes).min().unwrap_or(0),
        all.iter().map(|c| c.cache_bytes).max().unwrap_or(0),
    );
    // Two halves of an X3D differ by a factor of three.
    if small > 0 && big >= small * 2 {
        pick(&|c| c.cache_bytes == small)
    } else {
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command};

    /// A harmless child process that ends with the test.
    struct Sleeper(Child);
    impl Sleeper {
        fn new() -> (Self, ProcessId) {
            use std::os::windows::process::CommandExt;
            let c = Command::new(crate::util::system32("ping.exe"))
                .args(["-n", "30", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .creation_flags(CREATE_NO_WINDOW.0)
                .spawn()
                .unwrap();
            let id = identify(c.id()).unwrap().0;
            (Self(c), id)
        }
    }
    impl Drop for Sleeper {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn quiet_and_back() {
        let (_c, id) = Sleeper::new();
        let before = level(&id).unwrap();
        let after = quiet(&before, Quiet::default());
        set_level(&id, &after).unwrap();
        assert_eq!(level(&id).unwrap(), after);
        assert_ne!(before, after);
        assert_eq!(
            restore_level(&id, &after, &before, &after).unwrap(),
            Outcome::Restored
        );
        assert_eq!(level(&id).unwrap(), before);
    }

    #[test]
    fn a_priority_the_user_set_later_stays() {
        let (_c, id) = Sleeper::new();
        let before = level(&id).unwrap();
        let after = quiet(&before, Quiet::default());
        set_level(&id, &after).unwrap();
        let user = Level {
            priority: HIGH_PRIORITY_CLASS.0,
            ..after.clone()
        };
        set_level(&id, &user).unwrap();
        assert_eq!(
            restore_level(&id, &level(&id).unwrap(), &before, &after).unwrap(),
            Outcome::ChangedSince
        );
        assert_eq!(
            level(&id).unwrap(),
            Level {
                priority: HIGH_PRIORITY_CLASS.0,
                ..before
            }
        );
    }

    #[test]
    fn suspend_resume_and_end() {
        let (mut c, id) = Sleeper::new();
        suspend(&id).unwrap();
        resume(&id).unwrap();
        resume(&id).unwrap();
        assert!(is_alive(&id) && !wait_end(&id, 10));
        c.0.kill().unwrap();
        c.0.wait().unwrap();
        assert!(!is_alive(&id) && wait_end(&id, 10));
        assert!(matches!(suspend(&id), Err(Error::NotFound(_))));
    }

    #[test]
    fn another_process_with_the_same_number_is_not_touched() {
        let (_c, id) = Sleeper::new();
        let other = ProcessId {
            created: id.created + 1,
            ..id
        };
        assert!(matches!(level(&other), Err(Error::NotFound(_))));
        assert!(matches!(suspend(&other), Err(Error::NotFound(_))));
    }

    #[test]
    fn windows_itself_is_refused() {
        let me = identify(std::process::id()).unwrap().0;
        assert!(matches!(suspend(&me), Err(Error::Blocked(_))));
        let lsass = ProcessId {
            pid: 900,
            created: 1,
            name: "lsass.exe".into(),
        };
        assert!(matches!(suspend(&lsass), Err(Error::Blocked(_))));
    }

    fn core(set: u32, class: u8, cache_bytes: u64) -> Core {
        Core {
            set,
            core: set as u8,
            class,
            cache: 0,
            cache_bytes,
        }
    }

    #[test]
    fn background_cores_by_processor_kind() {
        let mb = 1 << 20;
        assert!(background_cores(&[core(1, 0, 96 * mb), core(2, 0, 96 * mb)]).is_empty());
        assert_eq!(
            background_cores(&[core(1, 1, 30 * mb), core(2, 0, 30 * mb)]),
            [2]
        );
        assert_eq!(
            background_cores(&[core(1, 0, 96 * mb), core(2, 0, 32 * mb)]),
            [2]
        );
        assert!(background_cores(&[]).is_empty());
        let real = cores();
        assert!(!real.is_empty() && real.iter().all(|c| c.set > 0));
    }

    #[test]
    fn quiet_never_raises() {
        let low = Level {
            priority: IDLE_PRIORITY_CLASS.0,
            eco: (0, 0),
            memory: 1,
            io: Some(0),
            cpu_sets: vec![7],
        };
        let q = quiet(
            &low,
            Quiet {
                cores: true,
                ..Default::default()
            },
        );
        assert_eq!(
            (q.priority, q.memory, q.io, q.cpu_sets),
            (low.priority, 1, Some(0), vec![7])
        );
    }
}
