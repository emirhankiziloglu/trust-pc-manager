//! Counts the frames games hand to Windows, from the events Windows itself writes (ETW).
//!
//! Nothing is loaded into the game and none of its memory is read. What is measured is the moment a frame is
//! handed over ("rendered"). Whether and when the screen showed it is a different question that this module does
//! not answer; recordings from PresentMon and CapFrameX that contain it can be imported.
//!
//! Windows lets administrators and members of "Performance Log Users" listen.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_SUCCESS};
use windows::Win32::NetworkManagement::NetManagement::{
    NetLocalGroupAddMembers, NetLocalGroupDelMembers,
};
use windows::Win32::Security::*;
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::Performance::QueryPerformanceFrequency;
use windows::core::{BOOL, GUID, PCWSTR, PWSTR};

use crate::util::wide;
use crate::{Error, Result};

const DXGI: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
const D3D9: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);
const DXGKRNL: GUID = GUID::from_u128(0x802EC45A_1E99_4B83_9920_87C98277BA9D);
const NETWORK: GUID = GUID::from_u128(0x7DD42A49_5329_4832_8DFD_43D979153A88);

/// The present of a frame: chain address, or 0 when the graphics kernel counted it (Vulkan, OpenGL).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub pid: u32,
    pub chain: u64,
    /// Microseconds on the clock of this PC.
    pub at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    pub frames: Vec<Frame>,
    /// Bytes per process: (pid, received, sent)
    pub net: Vec<(u32, u64, u64)>,
    /// Events Windows had to drop since the start. Not zero: some frame times are wrong.
    pub lost: u32,
}

struct Inner {
    ticks_per_second: u64,
    /// Presents that have started, by thread: (event that ends it, chain, tick)
    open: HashMap<u32, (u16, u64, i64)>,
    frames: Vec<Frame>,
    net: HashMap<u32, (u64, u64)>,
}

/// Results that mean "nothing was shown": minimised, screen mode changing, secure desktop.
fn shown(result: u32) -> bool {
    (result as i32) >= 0 && ![0x087A_0001, 0x087A_0008, 0x087A_0005, 0x0876_0878].contains(&result)
}

struct Payload<'a>(&'a [u8]);
impl Payload<'_> {
    fn u32(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.0.get(at..at + 4)?.try_into().ok()?))
    }
    fn pointer(&self, narrow: bool) -> Option<u64> {
        if narrow {
            self.u32(0).map(u64::from)
        } else {
            Some(u64::from_le_bytes(self.0.get(..8)?.try_into().ok()?))
        }
    }
}

impl Inner {
    fn new() -> Self {
        let mut f = 0;
        let _ = unsafe { QueryPerformanceFrequency(&mut f) };
        Self {
            ticks_per_second: f.max(1) as u64,
            open: HashMap::new(),
            frames: vec![],
            net: HashMap::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn event(
        &mut self,
        provider: &GUID,
        id: u16,
        pid: u32,
        tid: u32,
        tick: i64,
        narrow: bool,
        data: &[u8],
    ) {
        let p = Payload(data);
        match (*provider, id) {
            (DXGI, 42 | 55) | (D3D9, 1) => {
                let width = if narrow { 4 } else { 8 };
                // DXGI_PRESENT_TEST asks a question and shows nothing.
                let test = *provider == DXGI && p.u32(width).is_some_and(|f| f & 1 != 0);
                // Present can call the overlay version of itself: the outer call is the frame.
                if let (Some(chain), false, false) =
                    (p.pointer(narrow), test, self.open.contains_key(&tid))
                {
                    self.open.insert(tid, (id + 1, chain, tick));
                }
            }
            (DXGI, 43 | 56) | (D3D9, 2) => {
                if self.open.get(&tid).is_some_and(|o| o.0 == id)
                    && let Some((_, chain, start)) = self.open.remove(&tid)
                    && p.u32(0).is_none_or(shown)
                {
                    self.push(pid, chain.max(1), start);
                }
            }
            (DXGKRNL, 184) => self.push(pid, 0, tick),
            // Kernel-Network: sent and received, TCP and UDP, IPv4 and IPv6. All start with process and size.
            (NETWORK, 10 | 26 | 42 | 58) => self.traffic(&p, 0, 1),
            (NETWORK, 11 | 27 | 43 | 59) => self.traffic(&p, 1, 0),
            _ => {}
        }
        // A present whose end was lost must not block its thread for good.
        if self.open.len() > 256 {
            self.open.clear();
        }
    }

    fn push(&mut self, pid: u32, chain: u64, tick: i64) {
        // Nobody collects: the app hangs or is suspended. Better a gap than memory without end.
        if self.frames.len() < 200_000 {
            let at = (tick as u128 * 1_000_000 / self.ticks_per_second as u128) as u64;
            self.frames.push(Frame { pid, chain, at });
        }
    }

    fn traffic(&mut self, p: &Payload, down: u64, up: u64) {
        if let (Some(pid), Some(size)) = (p.u32(0), p.u32(4)) {
            let e = self.net.entry(pid).or_default();
            e.0 += down * size as u64;
            e.1 += up * size as u64;
        }
    }
}

unsafe extern "system" fn on_event(r: *mut EVENT_RECORD) {
    unsafe {
        let r = &*r;
        let Some(inner) = (r.UserContext as *const Mutex<Inner>).as_ref() else {
            return;
        };
        let data = if r.UserData.is_null() {
            &[]
        } else {
            std::slice::from_raw_parts(r.UserData as *const u8, r.UserDataLength as usize)
        };
        let h = &r.EventHeader;
        let narrow = h.Flags as u32 & EVENT_HEADER_FLAG_32_BIT_HEADER != 0;
        if let Ok(mut i) = inner.lock() {
            i.event(
                &h.ProviderId,
                h.EventDescriptor.Id,
                h.ProcessId,
                h.ThreadId,
                h.TimeStamp,
                narrow,
                data,
            );
        }
    }
}

/// `EVENT_TRACE_PROPERTIES` with room for the names Windows writes behind it.
#[repr(C)]
struct Properties {
    head: EVENT_TRACE_PROPERTIES,
    names: [u16; 1024],
}

impl Properties {
    fn new(mode: u32) -> Box<Self> {
        let mut p = Box::new(Properties {
            head: EVENT_TRACE_PROPERTIES::default(),
            names: [0; 1024],
        });
        p.head.Wnode.BufferSize = size_of::<Properties>() as u32;
        p.head.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        // Time stamps from the performance counter.
        p.head.Wnode.ClientContext = 1;
        p.head.BufferSize = 64;
        p.head.MinimumBuffers = 16;
        p.head.MaximumBuffers = 128;
        p.head.FlushTimer = 1;
        p.head.LogFileMode = mode;
        p.head.LoggerNameOffset = std::mem::offset_of!(Properties, names) as u32;
        p
    }
}

fn enable(
    session: CONTROLTRACE_HANDLE,
    provider: &GUID,
    any: u64,
    level: u8,
    ids: &[u16],
) -> Result<()> {
    // EVENT_FILTER_EVENT_ID with a variable number of ids: only these events are written at all.
    let mut filter: Vec<u16> = vec![1, ids.len() as u16];
    filter.extend(ids);
    let mut desc = EVENT_FILTER_DESCRIPTOR {
        Ptr: filter.as_ptr() as u64,
        Size: (filter.len() * 2) as u32,
        Type: EVENT_FILTER_TYPE_EVENT_ID,
    };
    let params = ENABLE_TRACE_PARAMETERS {
        Version: ENABLE_TRACE_PARAMETERS_VERSION_2,
        EnableFilterDesc: &mut desc,
        FilterDescCount: 1,
        ..Default::default()
    };
    unsafe {
        EnableTraceEx2(
            session,
            provider,
            EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
            level,
            any,
            0,
            0,
            Some(&params),
        )
        .ok()?
    };
    Ok(())
}

pub struct Tracer {
    session: CONTROLTRACE_HANDLE,
    name: Vec<u16>,
    inner: Arc<Mutex<Inner>>,
    reader: Option<std::thread::JoinHandle<()>>,
}

impl Tracer {
    /// `Error::NeedsAdmin` when Windows does not let this user listen.
    pub fn start(network: bool) -> Result<Self> {
        Self::named("TRust PC Manager frames", network)
    }

    fn named(name: &str, network: bool) -> Result<Self> {
        let name = wide(name);
        let id = PCWSTR(name.as_ptr());
        let mut session = CONTROLTRACE_HANDLE::default();
        let begin = |s: &mut _| unsafe {
            StartTraceW(s, id, &mut Properties::new(EVENT_TRACE_REAL_TIME_MODE).head)
        };
        let mut r = begin(&mut session);
        if r == ERROR_ALREADY_EXISTS {
            // Left behind by a copy of this app that was killed: sessions outlive their program.
            let _ = unsafe {
                ControlTraceW(
                    CONTROLTRACE_HANDLE::default(),
                    id,
                    &mut Properties::new(0).head,
                    EVENT_TRACE_CONTROL_STOP,
                )
            };
            r = begin(&mut session);
        }
        match r {
            ERROR_SUCCESS => {}
            ERROR_ACCESS_DENIED => return Err(Error::NeedsAdmin),
            e => return Err(windows::core::Error::from(e).into()),
        }
        let mut me = Self {
            session,
            name,
            inner: Arc::new(Mutex::new(Inner::new())),
            reader: None,
        };
        enable(session, &DXGI, 0x8000_0000_0000_0002, 5, &[42, 43, 55, 56])?;
        enable(session, &D3D9, 0x8000_0000_0000_0002, 5, &[1, 2])?;
        enable(session, &DXGKRNL, 0x0800_0001, 5, &[184])?;
        if network {
            enable(
                session,
                &NETWORK,
                0x30,
                5,
                &[10, 11, 26, 27, 42, 43, 58, 59],
            )?;
        }
        me.reader = Some(read(me.name.clone(), true, me.inner.clone())?);
        Ok(me)
    }

    /// Everything since the last call.
    pub fn take(&self) -> Batch {
        let mut p = Properties::new(0);
        let ok = unsafe {
            ControlTraceW(
                self.session,
                PCWSTR::null(),
                &mut p.head,
                EVENT_TRACE_CONTROL_QUERY,
            )
        } == ERROR_SUCCESS;
        let lost = if ok {
            p.head.EventsLost + p.head.LogBuffersLost + p.head.RealTimeBuffersLost
        } else {
            0
        };
        let mut i = self.inner.lock().unwrap();
        let frames = std::mem::take(&mut i.frames);
        Batch {
            frames,
            net: i.net.drain().map(|(p, (d, u))| (p, d, u)).collect(),
            lost,
        }
    }
}

impl Drop for Tracer {
    fn drop(&mut self) {
        let _ = unsafe {
            ControlTraceW(
                self.session,
                PCWSTR::null(),
                &mut Properties::new(0).head,
                EVENT_TRACE_CONTROL_STOP,
            )
        };
        if let Some(t) = self.reader.take() {
            let _ = t.join();
        }
    }
}

/// Feeds events from a live session or a file into `inner` until the source ends.
fn read(
    mut source: Vec<u16>,
    live: bool,
    inner: Arc<Mutex<Inner>>,
) -> Result<std::thread::JoinHandle<()>> {
    let mut log = EVENT_TRACE_LOGFILEW::default();
    let name = PWSTR(source.as_mut_ptr());
    if live {
        log.LoggerName = name
    } else {
        log.LogFileName = name
    }
    log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_EVENT_RECORD
        | PROCESS_TRACE_MODE_RAW_TIMESTAMP
        | if live {
            PROCESS_TRACE_MODE_REAL_TIME
        } else {
            0
        };
    log.Anonymous2.EventRecordCallback = Some(on_event);
    log.Context = Arc::as_ptr(&inner) as *mut c_void;
    let h = unsafe { OpenTraceW(&mut log) };
    if h.Value == u64::MAX {
        return Err(windows::core::Error::from_thread().into());
    }
    Ok(std::thread::spawn(move || {
        unsafe {
            let _ = ProcessTrace(&[h], None, None);
            let _ = CloseTrace(h);
        }
        // The callback borrowed it until here.
        drop((inner, source));
    }))
}

// ---- permission ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Ready,
    /// The user is a member by now, but Windows only notices at the next sign-in.
    SignInAgain,
    NeedsPermission,
}

/// "Performance Log Users", whatever Windows calls it in the user's language.
fn group() -> Result<(Vec<u8>, Vec<u16>)> {
    let mut sid = vec![0u8; SECURITY_MAX_SID_SIZE as usize];
    let (mut n, mut name, mut domain) = (sid.len() as u32, [0u16; 256], [0u16; 256]);
    unsafe {
        let p = PSID(sid.as_mut_ptr() as _);
        CreateWellKnownSid(WinBuiltinPerfLoggingUsersSid, None, Some(p), &mut n)?;
        let (mut a, mut b, mut kind) = (256, 256, SID_NAME_USE::default());
        LookupAccountSidW(
            None,
            p,
            Some(PWSTR(name.as_mut_ptr())),
            &mut a,
            Some(PWSTR(domain.as_mut_ptr())),
            &mut b,
            &mut kind,
        )?;
    }
    let end = name.iter().position(|c| *c == 0).unwrap_or(0);
    Ok((sid, name[..=end].to_vec()))
}

pub fn access() -> Access {
    let Ok((mut sid, name)) = group() else {
        return Access::NeedsPermission;
    };
    let mut member = BOOL(0);
    let ok =
        unsafe { CheckTokenMembership(None, PSID(sid.as_mut_ptr() as _), &mut member) }.is_ok();
    if crate::util::is_elevated() || (ok && member.as_bool()) {
        Access::Ready
    } else if own_sid().is_ok_and(|me| listed(&name, &me)) {
        Access::SignInAgain
    } else {
        Access::NeedsPermission
    }
}

fn listed(group: &[u16], sid: &[u8]) -> bool {
    use windows::Win32::NetworkManagement::NetManagement::{
        LOCALGROUP_MEMBERS_INFO_0, MAX_PREFERRED_LENGTH, NetApiBufferFree, NetLocalGroupGetMembers,
    };
    unsafe {
        let (mut buf, mut read, mut total) = (std::ptr::null_mut(), 0, 0);
        if NetLocalGroupGetMembers(
            None,
            PCWSTR(group.as_ptr()),
            0,
            &mut buf,
            MAX_PREFERRED_LENGTH,
            &mut read,
            &mut total,
            None,
        ) != 0
            || buf.is_null()
        {
            return false;
        }
        let members =
            std::slice::from_raw_parts(buf as *const LOCALGROUP_MEMBERS_INFO_0, read as usize);
        let found = members
            .iter()
            .any(|m| EqualSid(m.lgrmi0_sid, PSID(sid.as_ptr() as _)).is_ok());
        NetApiBufferFree(Some(buf as _));
        found
    }
}

/// SID of the user a process runs as.
pub fn sid_of(process: windows::Win32::Foundation::HANDLE) -> Result<Vec<u8>> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::OpenProcessToken;
    unsafe {
        let mut token = Default::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let mut buf = [0u64; 32];
        let mut n = 0;
        let r = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as _),
            size_of_val(&buf) as u32,
            &mut n,
        );
        let _ = CloseHandle(token);
        r?;
        let sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
        Ok(std::slice::from_raw_parts(sid.0 as *const u8, GetLengthSid(sid) as usize).to_vec())
    }
}

fn own_sid() -> Result<Vec<u8>> {
    sid_of(unsafe { windows::Win32::System::Threading::GetCurrentProcess() })
}

/// Needs administrator rights. `user` is taken from the calling process, never from a request.
pub fn set_member(user: &[u8], on: bool) -> Result<()> {
    let (_, name) = group()?;
    let info = PSID(user.as_ptr() as _);
    let (g, p) = (PCWSTR(name.as_ptr()), &info as *const _ as *const u8);
    let r = unsafe {
        if on {
            NetLocalGroupAddMembers(None, g, 0, p, 1)
        } else {
            NetLocalGroupDelMembers(None, g, 0, p, 1)
        }
    };
    // Already in, or already out.
    match r {
        0 | 1378 | 1377 => Ok(()),
        5 => Err(Error::NeedsAdmin),
        e => Err(std::io::Error::from_raw_os_error(e as i32).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(events: &[(GUID, u16, u32, i64, &[u8])]) -> Vec<Frame> {
        let mut i = Inner::new();
        i.ticks_per_second = 1_000_000;
        for (p, id, tid, tick, data) in events {
            i.event(p, *id, 7, *tid, *tick, false, data);
        }
        i.frames
    }

    fn start(chain: u64, flags: u32) -> Vec<u8> {
        [
            chain.to_le_bytes().as_slice(),
            &flags.to_le_bytes(),
            &1u32.to_le_bytes(),
        ]
        .concat()
    }

    #[test]
    fn a_frame_is_one_successful_present() {
        let (ok, hidden, failed) = (
            0u32.to_le_bytes(),
            0x087A_0001u32.to_le_bytes(),
            0x887A_0005u32.to_le_bytes(),
        );
        let (s, test) = (start(9, 0), start(9, 1));
        let f = feed(&[
            (DXGI, 42, 1, 100, &s),
            // The overlay call inside the same present.
            (DXGI, 55, 1, 101, &s),
            (DXGI, 56, 1, 102, &ok),
            (DXGI, 43, 1, 103, &ok),
            (DXGI, 42, 1, 200, &s),
            (DXGI, 43, 1, 201, &hidden),
            (DXGI, 42, 1, 300, &s),
            (DXGI, 43, 1, 301, &failed),
            (DXGI, 42, 1, 400, &test),
            (DXGI, 43, 1, 401, &ok),
            (D3D9, 1, 2, 500, &s),
            (D3D9, 2, 2, 510, &ok),
        ]);
        assert_eq!(
            f,
            [
                Frame {
                    pid: 7,
                    chain: 9,
                    at: 100
                },
                Frame {
                    pid: 7,
                    chain: 9,
                    at: 500
                }
            ]
        );
    }

    #[test]
    fn broken_events_are_ignored() {
        assert!(
            feed(&[
                (DXGI, 42, 1, 1, &[1, 2]),
                (DXGI, 43, 1, 2, &[]),
                (NETWORK, 10, 1, 3, &[0; 5])
            ])
            .is_empty()
        );
    }

    #[test]
    fn traffic_is_added_up_per_process() {
        let mut i = Inner::new();
        let data = |pid: u32, n: u32| [pid.to_le_bytes(), n.to_le_bytes()].concat();
        for (id, n) in [(10, 5), (11, 100), (27, 50), (42, 1)] {
            i.event(&NETWORK, id, 4, 1, 1, false, &data(33, n));
        }
        assert_eq!(i.net[&33], (150, 6));
    }

    #[test]
    fn asking_for_permission_state_works() {
        assert!(group().is_ok() && !own_sid().unwrap().is_empty());
        access();
        if !crate::util::is_elevated() && access() == Access::NeedsPermission {
            assert!(matches!(Tracer::start(false), Err(Error::NeedsAdmin)));
        }
    }

    /// Real events: this process draws on a real swap chain and records itself, which needs no extra rights.
    #[test]
    fn counts_the_presents_of_a_real_swap_chain() {
        let tmp = tempfile::tempdir().unwrap();
        let file = wide(tmp.path().join("own.etl"));
        let mut p = Properties::new(
            EVENT_TRACE_FILE_MODE_SEQUENTIAL
                | EVENT_TRACE_PRIVATE_LOGGER_MODE
                | EVENT_TRACE_PRIVATE_IN_PROC,
        );
        p.head.Wnode.Guid =
            GUID::from_u128(0x5a7e_0001_0000_4000_8000_0000_0000_0001 + std::process::id() as u128);
        p.head.LogFileNameOffset = (std::mem::offset_of!(Properties, names) + 1024) as u32;
        p.names[512..512 + file.len()].copy_from_slice(&file);
        let Some(chain) = swap_chain() else {
            return eprintln!("no graphics here");
        };
        let name = wide(format!("trust-test-{}", std::process::id()));
        let mut session = CONTROLTRACE_HANDLE::default();
        unsafe {
            StartTraceW(&mut session, PCWSTR(name.as_ptr()), &mut p.head)
                .ok()
                .unwrap()
        };
        // Private sessions know no event filter.
        unsafe {
            EnableTraceEx2(
                session,
                &DXGI,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
                5,
                0x8000_0000_0000_0002,
                0,
                0,
                None,
            )
            .ok()
            .unwrap()
        };
        for _ in 0..20 {
            unsafe { chain.Present(0, Default::default()).ok().unwrap() };
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let _ = unsafe { chain.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT_TEST) };
        let _ = unsafe {
            ControlTraceW(
                session,
                PCWSTR(name.as_ptr()),
                &mut Properties::new(EVENT_TRACE_PRIVATE_LOGGER_MODE | EVENT_TRACE_PRIVATE_IN_PROC)
                    .head,
                EVENT_TRACE_CONTROL_STOP,
            )
        };
        let inner = Arc::new(Mutex::new(Inner::new()));
        // Windows adds the process number to the name of a private file.
        let made = std::fs::read_dir(tmp.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        read(wide(made), false, inner.clone())
            .unwrap()
            .join()
            .unwrap();
        let frames = inner.lock().unwrap().frames.clone();
        use windows::core::Interface;
        assert_eq!(frames.len(), 20, "{frames:?}");
        assert!(
            frames
                .iter()
                .all(|f| f.pid == std::process::id() && f.chain == chain.as_raw() as u64)
        );
        assert!(frames.windows(2).all(|w| w[1].at - w[0].at >= 4_000));
    }

    fn swap_chain() -> Option<windows::Win32::Graphics::Dxgi::IDXGISwapChain> {
        use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*, Dxgi::*};
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::core::w;
        unsafe {
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("t"),
                WS_POPUP,
                0,
                0,
                64,
                64,
                None,
                None,
                None,
                None,
            )
            .ok()?;
            let desc = DXGI_SWAP_CHAIN_DESC {
                BufferDesc: DXGI_MODE_DESC {
                    Width: 64,
                    Height: 64,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    ..Default::default()
                },
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                OutputWindow: window,
                Windowed: true.into(),
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let (mut chain, mut device) = (None, None);
            [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP]
                .into_iter()
                .find_map(|t| {
                    D3D11CreateDeviceAndSwapChain(
                        None,
                        t,
                        Default::default(),
                        Default::default(),
                        None,
                        D3D11_SDK_VERSION,
                        Some(&desc),
                        Some(&mut chain),
                        Some(&mut device),
                        None,
                        None,
                    )
                    .ok()?;
                    chain.take()
                })
        }
    }
}
