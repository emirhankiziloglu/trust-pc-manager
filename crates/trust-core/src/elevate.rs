//! One UAC prompt, one fixed list of operations, then the helper exits.
//!
//! The app starts itself with `--elevated <pipe>`. The request goes over a named pipe, and both
//! sides check who is at the other end. The helper validates every parameter again: the request
//! comes from a process with fewer rights than itself.

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::core::{PCWSTR, PWSTR, w};

use crate::cleaner::{CleanOptions, CleanReport};
use crate::privacy::Before;
use crate::repair::{RepairReport, Tool};
use crate::safety::Guard;
use crate::services::StartType;
use crate::util::{Progress, is_elevated, now_ms, wide};
use crate::{
    Ctx, Error, Result, cleaner, frames, leftovers, privacy, repair, restore_point, services,
    startup,
};

/// Everything the helper can do. There is no "run this command" and no "write this value".
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Clean { ids: Vec<String>, scanned_at: u64, protected: Vec<PathBuf> },
    Startup { id: String, enabled: bool },
    ServiceStart { name: String, start: StartType },
    ServiceRun { name: String, run: bool },
    TweakApply { id: String },
    TweakRevert { id: String, before: Before },
    Leftovers { paths: Vec<PathBuf>, protected: Vec<PathBuf> },
    Repair { tool: Tool },
    RestorePoint,
    /// Counts frames and network traffic until it is cancelled or the app is gone.
    Trace {
        network: bool,
    },
    /// Lets the calling user count frames without administrator rights from the next sign-in on, or no longer.
    AllowTracing {
        on: bool,
    },
    Batch {
        ops: Vec<Op>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Done,
    Clean(CleanReport),
    Before(Before),
    Paths(Vec<PathBuf>),
    Repair(RepairReport),
    Batch(Vec<Result<Reply>>),
}

#[derive(Serialize, Deserialize)]
enum Message {
    Progress(Progress),
    End(Result<Reply>),
}

impl Op {
    fn execute(&self, ctx: &Ctx) -> Result<Reply> {
        match self {
            Op::Clean { ids, scanned_at, protected } => {
                // Only machine rules: the user's own files are cleaned without extra rights.
                let ids: Vec<String> =
                    cleaner::rules().iter().filter(|r| r.admin && ids.contains(&r.id)).map(|r| r.id.clone()).collect();
                let opt = CleanOptions { scanned_at: *scanned_at, recycle: false };
                cleaner::clean(&ids, &opt, &Guard::new(protected), ctx).map(Reply::Clean)
            }
            Op::Startup { id, enabled } => startup::set_enabled(id, *enabled).map(|_| Reply::Done),
            Op::ServiceStart { name, start } => services::set_start_type(name, *start).map(|_| Reply::Done),
            Op::ServiceRun { name, run } => services::set_running(name, *run).map(|_| Reply::Done),
            Op::TweakApply { id } => privacy::apply(id).map(Reply::Before),
            Op::TweakRevert { id, before } => privacy::revert(id, before).map(|_| Reply::Done),
            Op::Leftovers { paths, protected } => {
                leftovers::remove_folders(paths, &Guard::new(protected)).map(Reply::Paths)
            }
            Op::Repair { tool } => repair::run(*tool, ctx).map(Reply::Repair),
            Op::RestorePoint => restore_point::create("TRust PC Manager").map(|_| Reply::Done),
            Op::Trace { network } => {
                let t = frames::Tracer::start(*network)?;
                while !ctx.cancelled() {
                    std::thread::sleep(Duration::from_millis(500));
                    ctx.report(Progress {
                        frames: Some(t.take()),
                        ..Default::default()
                    });
                }
                Ok(Reply::Done)
            }
            Op::AllowTracing { on } => {
                let own = || frames::sid_of(unsafe { GetCurrentProcess() });
                frames::set_member(&CALLER.get().cloned().map_or_else(own, Ok)?, *on)
                    .map(|_| Reply::Done)
            }
            Op::Batch { ops } => Ok(Reply::Batch(
                ops.iter()
                    .map(|o| match o {
                        Op::Batch { .. } => Err(Error::Invalid("nested batch".into())),
                        _ => ctx.check().and_then(|_| o.execute(ctx)),
                    })
                    .collect(),
            )),
        }
    }
}

/// Who asked, as seen by the helper. It may run as another user when an administrator typed a password.
static CALLER: OnceLock<Vec<u8>> = OnceLock::new();

/// Runs with administrator rights: directly when we have them, otherwise through the helper.
pub fn run(op: &Op, ctx: &Ctx) -> Result<Reply> {
    if is_elevated() { op.execute(ctx) } else { through_helper(op, ctx) }
}

struct Owned(HANDLE);
impl Owned {
    fn wait(&self, ms: u32) -> bool {
        unsafe { WaitForSingleObject(self.0, ms) == WAIT_OBJECT_0 }
    }
}
unsafe impl Send for Owned {}
unsafe impl Sync for Owned {}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn server(name: &str, access: FILE_FLAGS_AND_ATTRIBUTES) -> Result<File> {
    unsafe {
        let h = CreateNamedPipeW(
            PCWSTR(wide(name).as_ptr()),
            access | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            65536,
            65536,
            0,
            None,
        );
        if h.is_invalid() {
            return Err(windows::core::Error::from_thread().into());
        }
        Ok(File::from_raw_handle(h.0))
    }
}

/// Blocks until somebody connects, then insists that it is our helper.
fn accept(pipe: &File, helper_pid: u32) -> Result<()> {
    unsafe {
        let h = HANDLE(pipe.as_raw_handle());
        if let Err(e) = ConnectNamedPipe(h, None)
            && e.code().0 as u32 != 0x8007_0217
        {
            return Err(e.into());
        }
        let mut pid = 0;
        GetNamedPipeClientProcessId(h, &mut pid)?;
        if pid == helper_pid { Ok(()) } else { Err(Error::Command("the helper did not start".into())) }
    }
}

fn through_helper(op: &Op, ctx: &Ctx) -> Result<Reply> {
    let base = format!(r"\\.\pipe\trust-{}-{:x}-{:x}", std::process::id(), now_ms(), op as *const _ as usize);
    // Two one-way pipes: a synchronous pipe cannot read and write at the same time.
    let to_helper = server(&format!("{base}-in"), PIPE_ACCESS_OUTBOUND)?;
    let from_helper = server(&format!("{base}-out"), PIPE_ACCESS_INBOUND)?;

    let exe = wide(std::env::current_exe()?);
    let args = wide(format!("--elevated {base}"));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info)? };
    let helper = Owned(info.hProcess);
    let pid = unsafe { GetProcessId(helper.0) };

    let connected = AtomicBool::new(false);
    let finished = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            // If the helper dies before connecting, connect ourselves to end the wait below.
            while !connected.load(Ordering::Relaxed) {
                if helper.wait(200) {
                    let _ = File::open(format!("{base}-in"));
                    let _ = File::options().write(true).open(format!("{base}-out"));
                    return;
                }
            }
        });
        let result = (|| {
            accept(&to_helper, pid)?;
            accept(&from_helper, pid)?;
            connected.store(true, Ordering::Relaxed);
            let mut out = &to_helper;
            writeln!(out, "{}", serde_json::to_string(op)?)?;
            scope.spawn(|| {
                while !finished.load(Ordering::Relaxed) {
                    if ctx.cancelled() {
                        let _ = writeln!(&to_helper, "cancel");
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(150));
                }
            });
            for line in BufReader::new(&from_helper).lines() {
                match serde_json::from_str(&line?)? {
                    Message::Progress(p) => ctx.report(p),
                    Message::End(r) => return r,
                }
            }
            Err(Error::Command("the helper stopped unexpectedly".into()))
        })();
        connected.store(true, Ordering::Relaxed);
        finished.store(true, Ordering::Relaxed);
        result
    })
}

/// The pipe must belong to another copy of this very program.
fn check_server(pipe: &File) -> Result<()> {
    unsafe {
        let mut pid = 0;
        GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut pid)?;
        let p = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(p.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)?;
        let theirs = PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
        let same =
            std::fs::canonicalize(theirs)? == std::fs::canonicalize(std::env::current_exe()?)?;
        if same {
            let _ = CALLER.set(frames::sid_of(p.0)?);
        }
        if same {
            Ok(())
        } else {
            Err(Error::Blocked("unknown caller".into()))
        }
    }
}

/// Entry point of `--elevated`.
pub fn helper_main(base: &str) -> Result<()> {
    if !is_elevated() || !base.starts_with(r"\\.\pipe\trust-") {
        return Err(Error::Invalid("helper".into()));
    }
    let input = File::open(format!("{base}-in"))?;
    check_server(&input)?;
    let output = File::options().write(true).open(format!("{base}-out"))?;
    check_server(&output)?;
    let mut lines = BufReader::new(input).lines();
    let op: Op = serde_json::from_str(&lines.next().ok_or_else(|| Error::Invalid("empty request".into()))??)?;

    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    // Anything after the request, including the app going away, means stop.
    std::thread::spawn(move || {
        let _ = lines.next();
        flag.store(true, Ordering::Relaxed);
    });
    let output = Arc::new(std::sync::Mutex::new(output));
    let sink = output.clone();
    let last = std::sync::Mutex::new(std::time::Instant::now() - Duration::from_secs(1));
    let ctx = Ctx::new(cancel, move |p| {
        let mut last = last.lock().unwrap();
        if p.frames.is_some() || last.elapsed() > Duration::from_millis(60) {
            *last = std::time::Instant::now();
            send(&sink, &Message::Progress(p));
        }
    });
    send(&output, &Message::End(op.execute(&ctx)));
    let out = output.lock().unwrap();
    let _ = unsafe { FlushFileBuffers(HANDLE(out.as_raw_handle())) };
    Ok(())
}

fn send(out: &std::sync::Mutex<File>, m: &Message) {
    if let Ok(s) = serde_json::to_string(m) {
        let _ = writeln!(out.lock().unwrap(), "{s}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_survive_the_pipe_format() {
        let op = Op::Batch { ops: vec![Op::RestorePoint, Op::ServiceStart { name: "X".into(), start: StartType::Manual }] };
        let text = serde_json::to_string(&op).unwrap();
        assert!(!text.contains('\n'));
        assert!(matches!(serde_json::from_str(&text).unwrap(), Op::Batch { ops } if ops.len() == 2));
        let m = serde_json::to_string(&Message::End(Err(Error::Blocked("a\nb".into())))).unwrap();
        assert!(!m.contains('\n'));
        assert!(matches!(serde_json::from_str(&m).unwrap(), Message::End(Err(Error::Blocked(s))) if s == "a\nb"));
    }

    #[test]
    fn helper_validates_what_it_gets() {
        let ctx = Ctx::quiet();
        assert!(Op::ServiceStart { name: "WinDefend".into(), start: StartType::Disabled }.execute(&ctx).is_err());
        assert!(Op::Leftovers { paths: vec![r"C:\Windows".into()], protected: vec![] }.execute(&ctx).is_err());
        let nested = Op::Batch { ops: vec![Op::Batch { ops: vec![] }] }.execute(&ctx).unwrap();
        assert!(matches!(nested, Reply::Batch(r) if r[0].is_err()));
        // A user rule sent to the helper is ignored.
        let r = Op::Clean { ids: vec!["user-temp".into()], scanned_at: 0, protected: vec![] }.execute(&ctx).unwrap();
        assert!(matches!(r, Reply::Clean(c) if c == CleanReport::default()));
    }

    #[test]
    fn helper_refuses_to_run_without_rights_or_pipe() {
        assert!(helper_main(r"\\.\pipe\other").is_err());
    }
}
