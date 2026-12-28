//! Reversible changes with a written record.
//!
//! The record of a change goes to disk with its old and its new value *before* the change is made. So after a
//! crash, a kill or a power cut every change can be judged by looking at Windows:
//! it still has our value: put the old one back; it has the old value: nothing happened yet;
//! it has another value: somebody changed it after us, and that choice stays.

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::{Path, PathBuf};

use crate::audio;
use crate::display::{self, HdrChange, ModeChange};
use crate::registry::{self, Raw, Snapshot};
use crate::tuning::{self, Level, ProcessId};
use crate::util::write_atomic;
use crate::{Error, Result, monitor, power};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Change {
    Value {
        before: Snapshot,
        after: Option<Raw>,
    },
    PowerPlan {
        before: String,
        after: String,
    },
    PowerMode {
        before: String,
        after: String,
    },
    /// A program that was asked to close and is started again afterwards.
    Closed {
        exe: PathBuf,
    },
    Level {
        process: ProcessId,
        before: Level,
        after: Level,
    },
    Suspended {
        process: ProcessId,
    },
    Mode(ModeChange),
    Hdr(HdrChange),
    MainScreen {
        before: String,
        after: String,
    },
    Sound {
        before: String,
        after: String,
    },
}

/// What putting back one change came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Restored,
    /// Nothing to do: it was never made, or the process or screen is gone.
    Nothing,
    /// Changed by the user or another program after us, so it was left alone.
    ChangedSince,
}

/// Three-way comparison behind every restore.
fn judge<T: PartialEq>(
    now: &T,
    before: &T,
    after: &T,
    restore: impl FnOnce() -> Result<()>,
) -> Result<Outcome> {
    if now == before {
        Ok(Outcome::Nothing)
    } else if now == after {
        restore().map(|_| Outcome::Restored)
    } else {
        Ok(Outcome::ChangedSince)
    }
}

impl Change {
    fn apply(&self) -> Result<()> {
        match self {
            Change::Value { before, after } => registry::write(&Snapshot {
                value: after.clone(),
                ..before.clone()
            }),
            Change::PowerPlan { after, .. } => power::set_plan_id(after),
            Change::PowerMode { after, .. } => power::set_mode_id(after),
            Change::Closed { exe } => {
                let name = exe_name(exe);
                // Still open, for example because of unsaved work: that is an answer to respect.
                if monitor::close_programs(std::slice::from_ref(&name)).contains(exe) {
                    Ok(())
                } else {
                    Err(Error::Command(format!("{name} stayed open")))
                }
            }
            Change::Level { process, after, .. } => tuning::set_level(process, after),
            Change::Suspended { process } => tuning::suspend(process),
            Change::Mode(m) => display::set_mode(m),
            Change::Hdr(h) => display::set_hdr(h, h.after),
            Change::MainScreen { after, .. } => display::set_primary(after),
            Change::Sound { after, .. } => audio::set_current(after),
        }
    }

    /// `rebooted`: Windows started again since the change, so processes are different ones now.
    fn revert(&self, rebooted: bool) -> Result<Outcome> {
        match self {
            Change::Value { before, after } => {
                let now = registry::read(before.hive, &before.path, &before.name)?;
                judge(&now, &before.value, after, || registry::write(before))
            }
            Change::PowerPlan { before, after } => judge(&power::plan_id()?, before, after, || {
                power::set_plan_id(before)
            }),
            Change::PowerMode { before, after } => match power::mode_id() {
                Some(now) => judge(&now, before, after, || power::set_mode_id(before)),
                None => Ok(Outcome::Nothing),
            },
            // After a reboot Windows starts programs the way the user set it up.
            Change::Closed { .. } | Change::Level { .. } | Change::Suspended { .. } if rebooted => {
                Ok(Outcome::Nothing)
            }
            Change::Closed { exe } => {
                if !exe.is_file() || monitor::is_running(exe) {
                    return Ok(Outcome::Nothing);
                }
                std::process::Command::new(exe)
                    .current_dir(exe.parent().unwrap_or(exe))
                    .spawn()?;
                Ok(Outcome::Restored)
            }
            Change::Level {
                process,
                before,
                after,
            } => match tuning::level(process) {
                Err(Error::NotFound(_)) => Ok(Outcome::Nothing),
                Err(e) => Err(e),
                Ok(now) => tuning::restore_level(process, &now, before, after),
            },
            Change::Suspended { process } => match tuning::resume(process) {
                Err(Error::NotFound(_)) => Ok(Outcome::Nothing),
                r => r.map(|_| Outcome::Restored),
            },
            // A temporary mode does not outlive Windows.
            Change::Mode(_) if rebooted => Ok(Outcome::Nothing),
            Change::Mode(m) => display::restore_mode(m),
            Change::Hdr(h) => match display::hdr_state(&h.screen) {
                Some(now) => judge(&now, &h.before, &h.after, || display::set_hdr(h, h.before)),
                None => Ok(Outcome::Nothing),
            },
            Change::MainScreen { before, after } => match display::primary() {
                Some(now) if display::mode(before).is_some() => {
                    judge(&now, before, after, || display::set_primary(before))
                }
                _ => Ok(Outcome::Nothing),
            },
            Change::Sound { before, after } => match audio::current() {
                // The old device may be unplugged by now.
                Some(now) if audio::devices()?.iter().any(|d| d.id == *before) => {
                    judge(&now, before, after, || audio::set_current(before))
                }
                _ => Ok(Outcome::Nothing),
            },
        }
    }

    /// The process this is about, if any.
    pub fn process(&self) -> Option<&ProcessId> {
        match self {
            Change::Level { process, .. } | Change::Suspended { process } => Some(process),
            _ => None,
        }
    }

    /// For messages and the history.
    pub fn label(&self) -> String {
        match self {
            Change::Value { before, .. } => before.name.clone(),
            Change::PowerPlan { .. } => "power plan".into(),
            Change::PowerMode { .. } => "power mode".into(),
            Change::Closed { exe } => exe_name(exe),
            Change::Level { process, .. } | Change::Suspended { process } => process.name.clone(),
            Change::Mode(m) => format!("{}x{} {} Hz", m.before.width, m.before.height, m.before.hz),
            Change::Hdr(_) => "HDR".into(),
            Change::MainScreen { .. } => "main screen".into(),
            Change::Sound { .. } => "sound device".into(),
        }
    }
}

fn exe_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restored {
    pub restored: usize,
    /// Left alone, because somebody changed them after us.
    pub changed_since: Vec<String>,
    pub failed: Vec<(String, String)>,
}

/// A record on disk: some state of type `T` that carries the list of changes.
pub trait Record: Serialize + for<'a> Deserialize<'a> {
    fn changes(&mut self) -> &mut Vec<Change>;
    /// Unix time in ms of the first change.
    fn since(&self) -> u64;
}

pub struct Store {
    pub dir: PathBuf,
    pub name: &'static str,
}

impl Store {
    fn file(&self) -> PathBuf {
        self.dir.join(format!("{}.json", self.name))
    }

    /// The app, the watchdog and the uninstaller are different processes. Held until dropped.
    pub fn lock(&self) -> Result<File> {
        std::fs::create_dir_all(&self.dir)?;
        let f = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join(format!("{}.lock", self.name)))?;
        f.lock()?;
        Ok(f)
    }

    pub fn load<T: Record>(&self) -> Option<T> {
        serde_json::from_slice(&std::fs::read(self.file()).ok()?).ok()
    }

    /// Flushed to the disk itself: the record has to survive a power cut that the change survives.
    pub fn save<T: Record>(&self, record: &T) -> Result<()> {
        write_atomic(&self.file(), &serde_json::to_vec(record)?)?;
        File::options().write(true).open(self.file())?.sync_all()?;
        Ok(())
    }

    pub fn remove(&self) -> Result<()> {
        match std::fs::remove_file(self.file()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// Writes the record, then makes the change. A change that fails leaves no record behind, unless undoing the
    /// half-made change fails as well.
    pub fn make<T: Record>(&self, record: &mut T, change: Change) -> Result<()> {
        record.changes().push(change.clone());
        if let Err(e) = self.save(record) {
            record.changes().pop();
            return Err(e);
        }
        if let Err(e) = change.apply() {
            if change.revert(false).is_ok() {
                record.changes().pop();
                self.save(record)?;
            }
            return Err(e);
        }
        Ok(())
    }

    /// Puts everything back, newest first. What fails stays in the record for the next try.
    pub fn restore<T: Record>(&self, record: &mut T) -> Result<Restored> {
        let rebooted = record.since() < started_at();
        self.restore_where(record, rebooted, |_| true)
    }

    pub fn restore_where<T: Record>(
        &self,
        record: &mut T,
        rebooted: bool,
        which: impl Fn(&Change) -> bool,
    ) -> Result<Restored> {
        let mut out = Restored::default();
        let mut keep = vec![];
        while let Some(c) = record.changes().pop() {
            if !which(&c) {
                keep.push(c);
                continue;
            }
            match c.revert(rebooted) {
                Ok(Outcome::Restored) => out.restored += 1,
                Ok(Outcome::Nothing) => {}
                Ok(Outcome::ChangedSince) => out.changed_since.push(c.label()),
                Err(e) => {
                    out.failed.push((c.label(), e.to_string()));
                    keep.push(c);
                }
            }
        }
        keep.reverse();
        *record.changes() = keep;
        self.save(record)?;
        Ok(out)
    }
}

/// When Windows started, Unix time in ms.
fn started_at() -> u64 {
    crate::util::now_ms()
        .saturating_sub(unsafe { windows::Win32::System::SystemInformation::GetTickCount64() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Hive;
    use crate::util::now_ms;

    #[derive(Serialize, Deserialize, Default)]
    struct Rec {
        since: u64,
        changes: Vec<Change>,
    }
    impl Record for Rec {
        fn changes(&mut self) -> &mut Vec<Change> {
            &mut self.changes
        }
        fn since(&self) -> u64 {
            self.since
        }
    }

    struct Key(String);
    impl Key {
        fn new(name: &str) -> Self {
            Key(format!(
                r"Software\TRustPCManagerTest\{name}{}",
                std::process::id()
            ))
        }
        fn get(&self) -> Option<u32> {
            registry::read_dword(Hive::Hkcu, &self.0, "v")
        }
        fn set(&self, v: u32) {
            registry::write(&Snapshot {
                hive: Hive::Hkcu,
                path: self.0.clone(),
                name: "v".into(),
                value: Some(Raw::dword(v)),
            })
            .unwrap();
        }
        fn change(&self, to: u32) -> Change {
            Change::Value {
                before: registry::capture(Hive::Hkcu, &self.0, "v").unwrap(),
                after: Some(Raw::dword(to)),
            }
        }
    }
    impl Drop for Key {
        fn drop(&mut self) {
            let _ = registry::delete_tree(Hive::Hkcu, &self.0);
        }
    }

    fn store(dir: &Path) -> Store {
        Store {
            dir: dir.into(),
            name: "test",
        }
    }

    #[test]
    fn survives_a_kill_right_after_the_change() {
        let (tmp, key) = (tempfile::tempdir().unwrap(), Key::new("kill"));
        key.set(1);
        let s = store(tmp.path());
        s.make(
            &mut Rec {
                since: now_ms(),
                ..Default::default()
            },
            key.change(2),
        )
        .unwrap();
        assert_eq!(key.get(), Some(2));
        // The first process is gone: only the file is left.
        let mut found: Rec = s.load().unwrap();
        assert_eq!(s.restore(&mut found).unwrap().restored, 1);
        assert_eq!(key.get(), Some(1));
        assert!(found.changes.is_empty());
    }

    #[test]
    fn a_kill_between_record_and_change_restores_nothing() {
        let (tmp, key) = (tempfile::tempdir().unwrap(), Key::new("between"));
        key.set(1);
        let s = store(tmp.path());
        s.save(&Rec {
            since: now_ms(),
            changes: vec![key.change(2)],
        })
        .unwrap();
        let out = s.restore(&mut s.load::<Rec>().unwrap()).unwrap();
        assert_eq!((out.restored, key.get()), (0, Some(1)));
    }

    #[test]
    fn a_later_choice_of_the_user_stays() {
        let (tmp, key) = (tempfile::tempdir().unwrap(), Key::new("user"));
        let s = store(tmp.path());
        let mut r = Rec {
            since: now_ms(),
            ..Default::default()
        };
        s.make(&mut r, key.change(2)).unwrap();
        key.set(3);
        let out = s.restore(&mut r).unwrap();
        assert_eq!((out.changed_since.len(), key.get()), (1, Some(3)));
        assert!(r.changes.is_empty());
    }

    #[test]
    fn the_same_value_changed_twice_goes_back_to_the_first() {
        let (tmp, key) = (tempfile::tempdir().unwrap(), Key::new("twice"));
        let s = store(tmp.path());
        let mut r = Rec {
            since: now_ms(),
            ..Default::default()
        };
        s.make(&mut r, key.change(2)).unwrap();
        s.make(&mut r, key.change(3)).unwrap();
        s.restore(&mut r).unwrap();
        assert_eq!(key.get(), None);
    }

    #[test]
    fn what_cannot_be_put_back_stays_on_record() {
        let tmp = tempfile::tempdir().unwrap();
        let s = store(tmp.path());
        let bad = Change::PowerPlan {
            before: "not a plan".into(),
            after: power::plan_id().unwrap(),
        };
        s.save(&Rec {
            since: now_ms(),
            changes: vec![bad.clone()],
        })
        .unwrap();
        let mut r: Rec = s.load().unwrap();
        assert_eq!(s.restore(&mut r).unwrap().failed.len(), 1);
        assert_eq!(s.load::<Rec>().unwrap().changes, vec![bad]);
    }

    #[test]
    fn a_failed_change_leaves_no_record() {
        let tmp = tempfile::tempdir().unwrap();
        let s = store(tmp.path());
        let mut r = Rec {
            since: now_ms(),
            ..Default::default()
        };
        let gone = ProcessId {
            pid: u32::MAX - 3,
            created: 1,
            name: "gone.exe".into(),
        };
        assert!(s.make(&mut r, Change::Suspended { process: gone }).is_err());
        assert!(s.load::<Rec>().unwrap().changes.is_empty());
    }

    #[test]
    fn programs_are_not_started_again_after_a_reboot() {
        let c = Change::Closed {
            exe: crate::util::system32("notepad.exe"),
        };
        assert_eq!(c.revert(true).unwrap(), Outcome::Nothing);
    }
}
