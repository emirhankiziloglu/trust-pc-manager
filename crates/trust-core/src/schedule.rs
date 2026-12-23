//! Automatic maintenance through Windows Task Scheduler. No background service of our own.

use std::path::Path;

use crate::cmd::{self, Encoding};
use crate::settings::{Frequency, Schedule};
use crate::util::{data_dir, system32};
use crate::{Error, Result};

pub const TASK: &str = r"TRustPCManager\Maintenance";

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn xml(s: &Schedule, exe: &Path) -> Result<String> {
    if s.hour > 23 || s.minute > 59 || s.weekday > 6 || !(1..=28).contains(&s.day) {
        return Err(Error::Invalid("schedule".into()));
    }
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
        "December",
    ];
    let when = match s.frequency {
        Frequency::Daily => "<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>".to_string(),
        Frequency::Weekly => format!(
            "<ScheduleByWeek><WeeksInterval>1</WeeksInterval><DaysOfWeek><{0}/></DaysOfWeek></ScheduleByWeek>",
            DAYS[s.weekday as usize]
        ),
        Frequency::Monthly => format!(
            "<ScheduleByMonth><DaysOfMonth><Day>{}</Day></DaysOfMonth><Months>{}</Months></ScheduleByMonth>",
            s.day,
            MONTHS.map(|m| format!("<{m}/>")).concat()
        ),
    };
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>TRust PC Manager: safe cleaning of temporary files.</Description></RegistrationInfo>
  <Triggers><CalendarTrigger><StartBoundary>2026-01-01T{:02}:{:02}:00</StartBoundary><Enabled>true</Enabled>{when}</CalendarTrigger></Triggers>
  <Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>true</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>true</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <ExecutionTimeLimit>PT1H</ExecutionTimeLimit>
    <Priority>8</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{}</Command><Arguments>--maintenance</Arguments></Exec></Actions>
</Task>"#,
        s.hour,
        s.minute,
        escape(&exe.display().to_string())
    ))
}

pub fn exists() -> bool {
    cmd::run(&system32("schtasks.exe"), &["/Query", "/TN", TASK], Encoding::Oem).is_ok_and(|o| o.code == 0)
}

/// Makes the Windows task match the settings.
pub fn sync(s: &Schedule, exe: &Path) -> Result<()> {
    let run = |args: &[&str]| {
        let out = cmd::run(&system32("schtasks.exe"), args, Encoding::Oem)?;
        if out.code == 0 { Ok(()) } else { Err(Error::Command(out.text.trim().into())) }
    };
    if !s.enabled {
        return if exists() { run(&["/Delete", "/TN", TASK, "/F"]) } else { Ok(()) };
    }
    let body = xml(s, exe)?;
    let file = data_dir().join("task.xml");
    let bytes: Vec<u8> = std::iter::once(0xFEFFu16).chain(body.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    crate::util::write_atomic(&file, &bytes)?;
    let r = run(&["/Create", "/TN", TASK, "/XML", &file.display().to_string(), "/F"]);
    let _ = std::fs::remove_file(&file);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_for_each_frequency() {
        let exe = Path::new(r"C:\Program Files\A & B\p.exe");
        let mut s = Schedule { hour: 3, minute: 5, weekday: 1, day: 28, ..Default::default() };
        let w = xml(&s, exe).unwrap();
        assert!(w.contains("T03:05:00") && w.contains("<Monday/>") && w.contains("A &amp; B"));
        assert!(w.contains("LeastPrivilege"));
        s.frequency = Frequency::Monthly;
        assert!(xml(&s, exe).unwrap().contains("<Day>28</Day>"));
        s.day = 31;
        assert!(xml(&s, exe).is_err());
    }
}
