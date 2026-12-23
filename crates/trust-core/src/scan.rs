//! The one-click scan. Read-only. Every point taken off the score belongs to a finding the user sees.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::System::SecurityCenter::*;

use crate::cleaner::{self, Scan};
use crate::privacy::TweakState;
use crate::registry::{self, Hive};
use crate::safety::Guard;
use crate::startup::StartupItem;
use crate::util::Progress;
use crate::winget::Update;
use crate::{Ctx, Result, monitor, privacy, startup, winget};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Good,
    Info,
    Advice,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub severity: Severity,
    pub count: u64,
    pub bytes: u64,
    pub points: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct SmartReport {
    pub score: u32,
    pub findings: Vec<Finding>,
    pub junk: Scan,
    pub privacy: Vec<TweakState>,
    pub startup: Vec<StartupItem>,
    /// `None`: winget is missing or did not answer.
    pub updates: Option<Vec<Update>>,
}

#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub junk_bytes: u64,
    pub junk_files: u64,
    pub privacy_open: u64,
    pub startup_on: u64,
    pub startup_missing: u64,
    pub disk_free: u64,
    pub disk_total: u64,
    pub updates: Option<u64>,
    pub antivirus_ok: Option<bool>,
    pub firewall_ok: Option<bool>,
    pub reboot: bool,
}

/// Pure, so the scoring can be tested and explained.
pub fn judge(f: &Facts) -> Vec<Finding> {
    let mut out = vec![];
    let mut add = |id: &str, count: u64, bytes: u64, points: u32, severity: Severity| {
        let severity = if points == 0 && severity != Severity::Info { Severity::Good } else { severity };
        out.push(Finding { id: id.into(), severity, count, bytes, points });
    };
    use Severity::*;
    const GB: u64 = 1 << 30;
    let junk = match f.junk_bytes {
        b if b >= 5 * GB => 15,
        b if b >= GB => 10,
        b if b >= GB / 5 => 5,
        _ => 0,
    };
    add("junk", f.junk_files, f.junk_bytes, junk, Advice);
    add("privacy", f.privacy_open, 0, f.privacy_open.min(10) as u32, Advice);
    add("startup_missing", f.startup_missing, 0, (f.startup_missing * 2).min(6) as u32, Advice);
    add("startup", f.startup_on, 0, if f.startup_on > 12 { 5 } else { 0 }, Advice);
    if let Some(n) = f.updates {
        add("updates", n, 0, if n > 5 { 10 } else if n > 0 { 5 } else { 0 }, Advice);
    }
    if f.disk_total > 0 {
        let free = f.disk_free as f64 / f.disk_total as f64;
        add("disk", 0, f.disk_free, if free < 0.05 { 20 } else if free < 0.12 { 10 } else { 0 }, Warning);
    }
    if let Some(ok) = f.antivirus_ok {
        add("antivirus", 0, 0, if ok { 0 } else { 25 }, Warning);
    }
    if let Some(ok) = f.firewall_ok {
        add("firewall", 0, 0, if ok { 0 } else { 15 }, Warning);
    }
    if f.reboot {
        add("reboot", 0, 0, 3, Advice);
    }
    out
}

pub fn score(findings: &[Finding]) -> u32 {
    100u32.saturating_sub(findings.iter().map(|f| f.points).sum())
}

/// Asks Windows Security Center, so other antivirus products count too.
fn protected(what: WSC_SECURITY_PROVIDER) -> Option<bool> {
    unsafe {
        // Stays -1 when the Security Center service is not running: then nothing is known.
        let mut h = WSC_SECURITY_PROVIDER_HEALTH(-1);
        (WscGetSecurityProviderHealth(what.0 as u32, &mut h).is_ok() && h.0 >= 0)
            .then_some(matches!(h, WSC_SECURITY_PROVIDER_HEALTH_GOOD | WSC_SECURITY_PROVIDER_HEALTH_SNOOZE))
    }
}

pub fn reboot_pending() -> bool {
    [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired",
    ]
    .iter()
    .any(|p| registry::export_tree(Hive::Hklm, p).is_ok())
}

/// Rules of the one-click scan: the ones ticked by default, including those that need admin.
pub fn junk_rules() -> Vec<String> {
    cleaner::rules().iter().filter(|r| r.default).map(|r| r.id.clone()).collect()
}

pub fn run(guard: &Guard, ctx: &Ctx) -> Result<SmartReport> {
    let done = AtomicU32::new(0);
    let step = |name: &str| {
        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
        ctx.report(Progress { percent: Some(n as f32 * 100.0 / 5.0), message: name.into(), ..Default::default() });
    };
    let silent = {
        // Sub-steps must not overwrite the overall percentage, but cancelling must reach them.
        let c = ctx.clone();
        move || c.silent()
    };
    std::thread::scope(|s| {
        let junk = s.spawn(|| {
            let r = cleaner::scan(&junk_rules(), guard, &silent());
            step("junk");
            r
        });
        let privacy = s.spawn(|| {
            let r = privacy::list();
            step("privacy");
            r
        });
        let startup = s.spawn(|| {
            let r = startup::list();
            step("startup");
            r
        });
        let updates = s.spawn(|| {
            let r = winget::updates(&silent()).ok();
            step("updates");
            r
        });
        let system = s.spawn(|| {
            let root = crate::util::system_root().display().to_string()[..2].to_uppercase();
            let disk = monitor::list_volumes().into_iter().find(|v| v.mount.to_uppercase().starts_with(&root));
            let r = (disk, protected(WSC_SECURITY_PROVIDER_ANTIVIRUS), protected(WSC_SECURITY_PROVIDER_FIREWALL), reboot_pending());
            step("system");
            r
        });
        let junk = junk.join().expect("scan thread")?;
        let privacy = privacy.join().expect("scan thread");
        let startup = startup.join().expect("scan thread");
        let updates = updates.join().expect("scan thread");
        let (disk, antivirus_ok, firewall_ok, reboot) = system.join().expect("scan thread");
        ctx.check()?;
        let usable = junk.reports.iter().filter(|r| r.blocked_by.is_none());
        let facts = Facts {
            junk_bytes: usable.clone().map(|r| r.bytes).sum(),
            junk_files: usable.map(|r| r.files).sum(),
            privacy_open: privacy.iter().filter(|t| t.recommended && t.available && !t.applied).count() as u64,
            startup_on: startup.iter().filter(|i| i.enabled).count() as u64,
            startup_missing: startup.iter().filter(|i| i.enabled && i.missing).count() as u64,
            disk_free: disk.as_ref().map_or(0, |d| d.free),
            disk_total: disk.as_ref().map_or(0, |d| d.total),
            updates: updates.as_ref().map(|u| u.len() as u64),
            antivirus_ok,
            firewall_ok,
            reboot,
        };
        let findings = judge(&facts);
        Ok(SmartReport { score: score(&findings), findings, junk, privacy, startup, updates })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_system_scores_100() {
        let f = Facts { disk_free: 50, disk_total: 100, updates: Some(0), antivirus_ok: Some(true), firewall_ok: Some(true), ..Default::default() };
        let j = judge(&f);
        assert_eq!(score(&j), 100);
        assert!(j.iter().all(|f| f.severity == Severity::Good));
    }

    #[test]
    fn points_match_findings_and_unknown_is_not_punished() {
        let f = Facts { junk_bytes: 2 << 30, disk_free: 1, disk_total: 100, antivirus_ok: Some(false), ..Default::default() };
        let j = judge(&f);
        assert_eq!(score(&j), 100 - 10 - 20 - 25);
        assert!(!j.iter().any(|f| f.id == "updates" || f.id == "firewall"));
    }
}
