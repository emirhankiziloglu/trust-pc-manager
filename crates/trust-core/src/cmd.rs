//! Running Windows' own tools without a console window, with live output.

use std::io::Read;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::TerminateProcess;

use crate::{Ctx, Result};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct Output {
    pub code: i32,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Encoding {
    /// Console code page (DISM, CHKDSK, schtasks).
    Oem,
    /// sfc.exe writes UTF-16 when redirected.
    Utf16,
    Utf8,
}

pub fn hidden(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null());
    c
}

pub fn run(exe: &Path, args: &[&str], enc: Encoding) -> Result<Output> {
    run_live(exe, args, enc, &Ctx::quiet(), |_| {})
}

/// Calls `on_line` for every line. Lines end at CR or LF, because progress bars only send CR.
pub fn run_live(exe: &Path, args: &[&str], enc: Encoding, ctx: &Ctx, mut on_line: impl FnMut(&str)) -> Result<Output> {
    let (mut reader, writer) = std::io::pipe()?;
    let mut command = hidden(exe);
    command.args(args).stdout(writer.try_clone()?).stderr(writer);
    let mut child = command.spawn()?;
    drop(command); // closes our copies of the write end, so the read below can finish

    // A silent child must be stoppable too, so cancellation is watched outside the read loop.
    let done = AtomicBool::new(false);
    let handle = child.as_raw_handle() as isize;
    let read = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                if ctx.cancelled() {
                    unsafe {
                        let _ = TerminateProcess(HANDLE(handle as *mut _), 1);
                    }
                    break;
                }
                std::thread::park_timeout(Duration::from_millis(200));
            }
        });
        let result = read_lines(&mut reader, enc, &mut on_line);
        done.store(true, Ordering::Relaxed);
        result
    });
    let code = child.wait()?.code().unwrap_or(-1);
    ctx.check()?;
    Ok(Output { code, text: read? })
}

fn read_lines(reader: &mut impl Read, enc: Encoding, on_line: &mut impl FnMut(&str)) -> Result<String> {
    let mut raw = Vec::new();
    let mut line = Vec::new();
    let mut text = String::new();
    let mut buf = [0u8; 4096];
    let unit = if enc == Encoding::Utf16 { 2 } else { 1 };
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        let usable = raw.len() - raw.len() % unit;
        for ch in raw.drain(..usable).collect::<Vec<_>>().chunks(unit) {
            let is_break = matches!(ch, [b'\r'] | [b'\n'] | [b'\r', 0] | [b'\n', 0]);
            if !is_break {
                line.extend_from_slice(ch);
                continue;
            }
            flush(&mut line, enc, &mut text, on_line);
        }
    }
    flush(&mut line, enc, &mut text, on_line);
    Ok(text)
}

fn flush(line: &mut Vec<u8>, enc: Encoding, text: &mut String, on_line: &mut impl FnMut(&str)) {
    if line.is_empty() {
        return;
    }
    let s = decode(line, enc);
    line.clear();
    let s = s.trim_end().trim_start_matches('\u{feff}');
    if !s.trim().is_empty() {
        on_line(s);
        text.push_str(s);
        text.push('\n');
    }
}

fn decode(bytes: &[u8], enc: Encoding) -> String {
    use windows::Win32::Globalization::{CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
    match enc {
        Encoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        Encoding::Utf16 => {
            let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units)
        }
        Encoding::Oem => unsafe {
            let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
            let len = MultiByteToWideChar(CP_OEMCP, flags, bytes, None);
            let mut out = vec![0u16; len.max(0) as usize];
            MultiByteToWideChar(CP_OEMCP, flags, bytes, Some(&mut out));
            String::from_utf16_lossy(&out)
        },
    }
}

/// First "12.3%" or "%12" (Turkish) in a line.
pub fn find_percent(line: &str) -> Option<f32> {
    let i = line.find('%')?;
    let digits = |c: &char| c.is_ascii_digit() || *c == '.' || *c == ',';
    let before: String = line[..i].trim_end().chars().rev().take_while(digits).collect();
    let mut s: String = before.chars().rev().collect();
    if s.is_empty() {
        s = line[i + 1..].trim_start().chars().take_while(digits).collect();
    }
    let v: f32 = s.trim_matches(['.', ',']).replace(',', ".").parse().ok()?;
    (0.0..=100.0).contains(&v).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::system32;

    #[test]
    fn percent_in_both_languages() {
        assert_eq!(find_percent("[=====  45.3%   ]"), Some(45.3));
        assert_eq!(find_percent("Doğrulama %45 tamamlandı."), Some(45.0));
        assert_eq!(find_percent("Verification 100% complete."), Some(100.0));
        assert_eq!(find_percent("no number"), None);
        assert_eq!(find_percent("%PATH%"), None);
    }

    #[test]
    fn reads_lines_and_exit_code() {
        let mut lines = vec![];
        let out = run_live(&system32("cmd.exe"), &["/c", "echo a& echo b& exit 3"], Encoding::Oem, &Ctx::quiet(), |l| {
            lines.push(l.to_string())
        })
        .unwrap();
        assert_eq!(out.code, 3);
        assert_eq!(lines, ["a", "b"]);
    }

    #[test]
    fn utf16_decodes() {
        let b: Vec<u8> = "şu".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&b, Encoding::Utf16), "şu");
    }
}
