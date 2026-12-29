//! History of everything the app changed, with what is needed to put it back.

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::gaming::GamingState;
use crate::registry::{Hive, KeyTree};
use crate::util::{data_dir, now_ms, write_atomic};
use crate::{Error, Result};

const MAX_ENTRIES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Clean,
    DevClean,
    Scheduled,
    Recycle,
    Leftovers,
    Uninstall,
    Startup,
    Service,
    Privacy,
    Preference,
    Gaming,
    Repair,
    Update,
    Install,
    RestorePoint,
    Process,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Done,
    Partial,
    Failed,
    Undone,
}

/// How to put things back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Undo {
    /// Restore these from the Recycle Bin.
    Recycled { paths: Vec<PathBuf>, keys: Vec<(Hive, KeyTree)> },
    Startup { id: String, enabled: bool },
    Service { name: String, start: crate::services::StartType },
    Privacy { id: String, before: crate::privacy::Before },
    Gaming { state: GamingState },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub time: u64,
    pub kind: Kind,
    pub status: Status,
    /// What was acted on: a program, a tweak id, a rule list.
    pub target: String,
    pub items: u64,
    pub bytes: u64,
    pub detail: Vec<String>,
    pub undo: Option<Undo>,
}

impl Entry {
    pub fn new(kind: Kind, target: impl Into<String>) -> Self {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let time = now_ms();
        Self {
            id: format!("{time:x}-{:x}-{:x}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)),
            time,
            kind,
            status: Status::Done,
            target: target.into(),
            items: 0,
            bytes: 0,
            detail: vec![],
            undo: None,
        }
    }
    pub fn undo(mut self, undo: Undo) -> Self {
        self.undo = Some(undo);
        self
    }
    pub fn sized(mut self, items: u64, bytes: u64) -> Self {
        self.items = items;
        self.bytes = bytes;
        self
    }
    pub fn status(mut self, status: Status) -> Self {
        self.status = status;
        self
    }
    pub fn detail(mut self, detail: Vec<String>) -> Self {
        self.detail = detail;
        self.detail.truncate(200);
        self
    }
}

pub struct Journal {
    dir: PathBuf,
}

impl Default for Journal {
    fn default() -> Self {
        Self { dir: data_dir() }
    }
}

impl Journal {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The scheduled run is another process, so the file is locked while it is rewritten.
    fn edit<T>(&self, f: impl FnOnce(&mut Vec<Entry>) -> Result<T>) -> Result<T> {
        std::fs::create_dir_all(&self.dir)?;
        let lock = File::options().create(true).truncate(false).write(true).open(self.dir.join("history.lock"))?;
        lock.lock()?;
        let mut entries = self.read();
        let out = f(&mut entries)?;
        let extra = entries.len().saturating_sub(MAX_ENTRIES);
        entries.drain(..extra);
        write_atomic(&self.dir.join("history.json"), &serde_json::to_vec(&entries)?)?;
        Ok(out)
    }

    fn read(&self) -> Vec<Entry> {
        let path = self.dir.join("history.json");
        let Ok(bytes) = std::fs::read(&path) else { return vec![] };
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            // Keep the unreadable file: it may hold undo data.
            let _ = std::fs::rename(&path, path.with_extension(format!("broken-{}.json", now_ms())));
            vec![]
        })
    }

    pub fn add(&self, entry: Entry) -> Result<String> {
        let id = entry.id.clone();
        self.edit(|e| {
            e.push(entry);
            Ok(())
        })?;
        Ok(id)
    }

    /// Newest first.
    pub fn list(&self) -> Vec<Entry> {
        let mut e = self.read();
        e.reverse();
        e
    }

    pub fn get(&self, id: &str) -> Result<Entry> {
        self.read().into_iter().find(|e| e.id == id).ok_or_else(|| Error::NotFound(id.into()))
    }

    pub fn mark_undone(&self, id: &str) -> Result<()> {
        self.edit(|e| {
            let entry = e.iter_mut().find(|e| e.id == id).ok_or_else(|| Error::NotFound(id.into()))?;
            entry.status = Status::Undone;
            entry.undo = None;
            Ok(())
        })
    }

    pub fn clear(&self) -> Result<()> {
        self.edit(|e| {
            e.clear();
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_list_undo_and_cap() {
        let tmp = tempfile::tempdir().unwrap();
        let j = Journal::at(tmp.path().into());
        let first = j.add(Entry::new(Kind::Clean, "a").sized(3, 10)).unwrap();
        let id = j
            .add(Entry::new(Kind::Startup, "b").undo(Undo::Startup { id: "x".into(), enabled: true }))
            .unwrap();
        assert_eq!(j.list()[0].id, id);
        j.mark_undone(&id).unwrap();
        let e = j.get(&id).unwrap();
        assert_eq!((e.status, e.undo), (Status::Undone, None));
        for i in 0..MAX_ENTRIES {
            j.add(Entry::new(Kind::Clean, i.to_string())).unwrap();
        }
        assert_eq!(j.list().len(), MAX_ENTRIES);
        assert!(j.get(&first).is_err());
    }

    /// One kind that cannot be read back would make the whole history count as damaged.
    #[test]
    fn every_undo_survives_the_file() {
        use crate::registry::{Raw, Snapshot};
        let raw = Raw { kind: 4, bytes: vec![1, 0, 0, 0] };
        let tree = KeyTree { name: "k".into(), values: vec![("v".into(), raw.clone())], keys: vec![] };
        let all = [
            Undo::Recycled { paths: vec!["C:\\x".into()], keys: vec![(Hive::Hklm, tree)] },
            Undo::Startup { id: "x".into(), enabled: false },
            Undo::Service { name: "s".into(), start: crate::services::StartType::AutoDelayed },
            Undo::Privacy { id: "tips".into(), before: Default::default() },
            Undo::Gaming {
                state: GamingState {
                    profile: crate::gaming::Profile::Work,
                    since: now_ms(),
                    automatic: false,
                    power: Some(crate::power::tests::sample()),
                    values: vec![Snapshot { hive: Hive::Hkcu, path: "p".into(), name: "n".into(), value: Some(raw) }],
                    closed: vec!["C:\\a.exe".into()],
                    preset: Default::default(),
                    game: None,
                    changes: vec![crate::changes::Change::Closed {
                        exe: "C:\\a.exe".into(),
                    }],
                    owner: None,
                    over: false,
                    notes: vec![],
                },
            },
        ];
        let tmp = tempfile::tempdir().unwrap();
        let j = Journal::at(tmp.path().into());
        for u in all.clone() {
            j.add(Entry::new(Kind::Clean, "x").undo(u)).unwrap();
        }
        let read: Vec<Undo> = j.list().into_iter().rev().filter_map(|e| e.undo).collect();
        assert_eq!(read, all);
    }

    #[test]
    fn damaged_history_is_kept_aside() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("history.json"), "{oops").unwrap();
        let j = Journal::at(tmp.path().into());
        j.add(Entry::new(Kind::Clean, "a")).unwrap();
        assert_eq!(j.list().len(), 1);
        let kept = std::fs::read_dir(tmp.path()).unwrap().flatten().any(|f| f.file_name().to_string_lossy().contains("broken"));
        assert!(kept);
    }
}
