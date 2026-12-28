use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{Error, Result};

/// One progress report. `percent` is only set when it is really known.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Progress {
    pub percent: Option<f32>,
    pub message: String,
    pub items: u64,
    pub bytes: u64,
    /// What the frame counter in the helper saw. Not for the UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<crate::frames::Batch>,
}

type Sink = dyn Fn(Progress) + Send + Sync;

/// Cancellation and progress for one job.
#[derive(Clone)]
pub struct Ctx {
    cancel: Arc<AtomicBool>,
    sink: Arc<Sink>,
}

impl Ctx {
    pub fn new(cancel: Arc<AtomicBool>, sink: impl Fn(Progress) + Send + Sync + 'static) -> Self {
        Self { cancel, sink: Arc::new(sink) }
    }
    /// No progress, never cancelled.
    pub fn quiet() -> Self {
        Self::new(Arc::default(), |_| {})
    }
    /// Same cancellation, no progress.
    pub fn silent(&self) -> Self {
        Self { cancel: self.cancel.clone(), sink: Arc::new(|_| {}) }
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    pub fn check(&self) -> Result<()> {
        if self.cancelled() { Err(Error::Cancelled) } else { Ok(()) }
    }
    pub fn report(&self, p: Progress) {
        (self.sink)(p)
    }
    pub fn message(&self, m: impl Into<String>) {
        self.report(Progress { message: m.into(), ..Default::default() })
    }
}

pub fn now_ms() -> u64 {
    to_ms(SystemTime::now())
}

pub fn to_ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn from_ms(ms: u64) -> SystemTime {
    UNIX_EPOCH + std::time::Duration::from_millis(ms)
}

pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Expands `%NAME%`. An unknown variable is an error: a half-expanded path must never be used.
pub fn expand_env(s: &str) -> Result<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let end = after.find('%').ok_or_else(|| Error::Invalid(s.into()))?;
        let name = &after[..end];
        let value = std::env::var(name).map_err(|_| Error::NotFound(format!("%{name}%")))?;
        if value.is_empty() {
            return Err(Error::NotFound(format!("%{name}%")));
        }
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

pub fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn system_root() -> PathBuf {
    env_path("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

/// Full path of a System32 tool, so a planted exe in the current folder is never started.
pub fn system32(exe: &str) -> PathBuf {
    system_root().join("System32").join(exe)
}

/// Whether `path` lies in `dir` or deeper. By text: Windows paths ignore case, and nothing has to exist.
pub fn is_below(path: &Path, dir: &Path) -> bool {
    let mut p = path.components();
    dir.components().all(|d| {
        p.next()
            .is_some_and(|c| c.as_os_str().eq_ignore_ascii_case(d.as_os_str()))
    }) && p.next().is_some()
}

/// COM for every thread, for as long as the program runs. Opening and closing it around each call is not safe here:
/// the last thread to close it takes it away from a Windows component that another thread is just loading.
pub fn com() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = unsafe { windows::Win32::System::Com::CoIncrementMTAUsage() };
    });
}

/// (used, total) in bytes, without the cost of a full system reading.
pub fn memory_status() -> (u64, u64) {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys)
}

/// Where settings, history and backups live.
pub fn data_dir() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(p) = env_path("TRUST_DATA_DIR") {
        return p;
    }
    env_path("LOCALAPPDATA").unwrap_or_else(std::env::temp_dir).join("TRustPCManager")
}

/// Write to a temporary file, then rename, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn is_elevated() -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut info = TOKEN_ELEVATION::default();
        let mut len = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut info as *mut _ as *mut _),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        let _ = CloseHandle(token);
        ok.is_ok() && info.TokenIsElevated != 0
    }
}

pub fn system_language_is_turkish() -> bool {
    // Low 10 bits are the language without the country: 0x1f is Turkish.
    unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() & 0x3ff == 0x1f }
}

/// Case-insensitive `*` / `?` match.
pub fn glob(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut pi, mut ni, mut star, mut mark) = (0, 0, None, 0);
    while ni < n.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ni;
            pi += 1;
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matches() {
        assert!(glob("thumbcache_*.db", "ThumbCache_256.db"));
        assert!(glob("*", ""));
        assert!(glob("a?c", "abc"));
        assert!(!glob("*.dmp", "a.dmp.txt"));
        assert!(!glob("", "x"));
    }

    #[test]
    fn unknown_variable_is_an_error() {
        assert!(expand_env(r"%TRUST_NO_SUCH_VAR%\Temp").is_err());
        assert!(expand_env("%broken").is_err());
        assert!(expand_env(r"%SystemRoot%\Temp").unwrap().to_lowercase().ends_with(r"windows\temp"));
    }
}
