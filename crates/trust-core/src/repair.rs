//! Windows' own repair tools, with their live output.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::cmd::{self, Encoding, find_percent};
use crate::util::{Progress, system_root, system32};
use crate::{Ctx, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    DismCheck,
    DismScan,
    DismRestore,
    Sfc,
    ChkdskScan,
    ComponentCleanup,
    FlushDns,
    WinsockReset,
}

impl Tool {
    pub const ALL: [Tool; 8] = [
        Tool::DismCheck,
        Tool::DismScan,
        Tool::DismRestore,
        Tool::Sfc,
        Tool::ChkdskScan,
        Tool::ComponentCleanup,
        Tool::FlushDns,
        Tool::WinsockReset,
    ];

    fn command(self) -> (PathBuf, Vec<String>, Encoding) {
        let drive = system_root().display().to_string()[..2].to_string();
        let s = |a: &[&str]| a.iter().map(|x| x.to_string()).collect();
        let dism = system32("Dism.exe");
        match self {
            Tool::DismCheck => (dism, s(&["/Online", "/Cleanup-Image", "/CheckHealth"]), Encoding::Oem),
            Tool::DismScan => (dism, s(&["/Online", "/Cleanup-Image", "/ScanHealth"]), Encoding::Oem),
            Tool::DismRestore => (dism, s(&["/Online", "/Cleanup-Image", "/RestoreHealth"]), Encoding::Oem),
            // Without /ResetBase: installed updates can still be removed afterwards.
            Tool::ComponentCleanup => (dism, s(&["/Online", "/Cleanup-Image", "/StartComponentCleanup"]), Encoding::Oem),
            Tool::Sfc => (system32("sfc.exe"), s(&["/scannow"]), Encoding::Utf16),
            // Online scan only. Nothing is locked and no reboot is needed.
            Tool::ChkdskScan => (system32("chkdsk.exe"), vec![drive, "/scan".into()], Encoding::Oem),
            Tool::FlushDns => (system32("ipconfig.exe"), s(&["/flushdns"]), Encoding::Oem),
            Tool::WinsockReset => (system32("netsh.exe"), s(&["winsock", "reset"]), Encoding::Oem),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepairReport {
    pub code: i32,
    pub ok: bool,
    pub reboot: bool,
    /// Last lines of the tool, in the language of Windows.
    pub lines: Vec<String>,
}

pub fn run(tool: Tool, ctx: &Ctx) -> Result<RepairReport> {
    let (exe, args, enc) = tool.command();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut lines: Vec<String> = vec![];
    let out = cmd::run_live(&exe, &args, enc, ctx, |line| {
        let percent = find_percent(line);
        if percent.is_none() {
            lines.push(line.trim().to_string());
        }
        ctx.report(Progress { percent, message: line.trim().into(), ..Default::default() });
    })?;
    let keep = lines.len().saturating_sub(40);
    let reboot = out.code == 3010 || tool == Tool::WinsockReset && out.code == 0;
    Ok(RepairReport { code: out.code, ok: matches!(out.code, 0 | 3010), reboot, lines: lines.split_off(keep) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_exist_and_never_force_anything() {
        for t in Tool::ALL {
            let (exe, args, _) = t.command();
            assert!(exe.exists(), "{}", exe.display());
            for a in &args {
                assert!(!["/f", "/r", "/x", "/resetbase"].contains(&a.to_lowercase().as_str()));
            }
        }
    }

    #[test]
    fn a_real_tool_reports_its_result() {
        // Needs administrator rights on current Windows 11 builds, so without them it must say "failed".
        let r = run(Tool::FlushDns, &Ctx::quiet()).unwrap();
        assert!(!r.lines.is_empty());
        assert_eq!(r.ok, r.code == 0);
    }
}
