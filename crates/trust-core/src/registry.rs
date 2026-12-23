//! Registry access with snapshots. A change is always "capture, write", and undo writes the capture.

use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use winreg::enums::*;
use winreg::{HKEY, RegKey, RegValue};

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hive {
    Hkcu,
    Hklm,
}

impl Hive {
    pub fn key(self) -> RegKey {
        RegKey::predef(match self {
            Hive::Hkcu => HKEY_CURRENT_USER as HKEY,
            Hive::Hklm => HKEY_LOCAL_MACHINE as HKEY,
        })
    }
}

/// Raw value: type number and bytes, so every registry type survives a round trip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Raw {
    pub kind: u32,
    pub bytes: Vec<u8>,
}

impl Raw {
    pub fn dword(v: u32) -> Self {
        Self { kind: 4, bytes: v.to_le_bytes().to_vec() }
    }
    pub fn string(s: &str) -> Self {
        Self { kind: 1, bytes: crate::util::wide(s).into_iter().flat_map(u16::to_le_bytes).collect() }
    }
    pub fn as_dword(&self) -> Option<u32> {
        (self.kind == 4).then(|| self.bytes.as_slice().try_into().ok().map(u32::from_le_bytes)).flatten()
    }
    fn to_value(&self) -> RegValue<'static> {
        RegValue { vtype: kind_from(self.kind), bytes: self.bytes.clone().into() }
    }
}

fn kind_from(k: u32) -> RegType {
    match k {
        1 => REG_SZ,
        2 => REG_EXPAND_SZ,
        3 => REG_BINARY,
        4 => REG_DWORD,
        5 => REG_DWORD_BIG_ENDIAN,
        6 => REG_LINK,
        7 => REG_MULTI_SZ,
        8 => REG_RESOURCE_LIST,
        9 => REG_FULL_RESOURCE_DESCRIPTOR,
        10 => REG_RESOURCE_REQUIREMENTS_LIST,
        11 => REG_QWORD,
        _ => REG_NONE,
    }
}

/// One value as it was at some moment. `value: None` means it did not exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub hive: Hive,
    pub path: String,
    pub name: String,
    pub value: Option<Raw>,
}

pub fn read(hive: Hive, path: &str, name: &str) -> Result<Option<Raw>> {
    let key = match hive.key().open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY) {
        Ok(k) => k,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    match key.get_raw_value(name) {
        Ok(v) => Ok(Some(Raw { kind: v.vtype as u32, bytes: v.bytes.into_owned() })),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn read_dword(hive: Hive, path: &str, name: &str) -> Option<u32> {
    read(hive, path, name).ok().flatten()?.as_dword()
}

pub fn capture(hive: Hive, path: &str, name: &str) -> Result<Snapshot> {
    Ok(Snapshot { hive, path: path.into(), name: name.into(), value: read(hive, path, name)? })
}

/// Writes the value, or removes it when `value` is `None`. Never creates a key just to delete from it.
pub fn write(snapshot: &Snapshot) -> Result<()> {
    let root = snapshot.hive.key();
    let flags = KEY_SET_VALUE | KEY_WOW64_64KEY;
    match &snapshot.value {
        Some(raw) => {
            let (key, _) = root.create_subkey_with_flags(&snapshot.path, flags)?;
            key.set_raw_value(&snapshot.name, &raw.to_value())?;
        }
        None => match root.open_subkey_with_flags(&snapshot.path, flags) {
            Ok(key) => match key.delete_value(&snapshot.name) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            },
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        },
    }
    Ok(())
}

/// Whole key, for undoing the removal of a program's leftover key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyTree {
    pub name: String,
    pub values: Vec<(String, Raw)>,
    pub keys: Vec<KeyTree>,
}

pub fn export_tree(hive: Hive, path: &str) -> Result<KeyTree> {
    fn walk(key: &RegKey, name: String, depth: u32) -> Result<KeyTree> {
        if depth > 32 {
            return Err(Error::Invalid("registry key is nested too deep".into()));
        }
        let mut values = vec![];
        for v in key.enum_values() {
            let (n, v) = v?;
            values.push((n, Raw { kind: v.vtype as u32, bytes: v.bytes.into_owned() }));
        }
        let mut keys = vec![];
        for k in key.enum_keys() {
            let k = k?;
            let sub = key.open_subkey_with_flags(&k, KEY_READ | KEY_WOW64_64KEY)?;
            keys.push(walk(&sub, k, depth + 1)?);
        }
        Ok(KeyTree { name, values, keys })
    }
    let key = hive.key().open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)?;
    walk(&key, path.into(), 0)
}

pub fn import_tree(hive: Hive, tree: &KeyTree) -> Result<()> {
    fn walk(parent: &RegKey, tree: &KeyTree) -> Result<()> {
        let (key, _) = parent.create_subkey_with_flags(&tree.name, KEY_ALL_ACCESS | KEY_WOW64_64KEY)?;
        for (n, raw) in &tree.values {
            key.set_raw_value(n, &raw.to_value())?;
        }
        tree.keys.iter().try_for_each(|k| walk(&key, k))
    }
    walk(&hive.key(), tree)
}

pub fn delete_tree(hive: Hive, path: &str) -> Result<()> {
    // At least "Software\Name": deleting a root branch must be impossible.
    if path.split('\\').filter(|p| !p.is_empty()).count() < 2 {
        return Err(Error::Blocked(path.into()));
    }
    let (parent, name) = path.rsplit_once('\\').ok_or_else(|| Error::Blocked(path.into()))?;
    let key = hive.key().open_subkey_with_flags(parent, KEY_ALL_ACCESS | KEY_WOW64_64KEY)?;
    Ok(key.delete_subkey_all(name)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r"Software\TRustPCManagerTest";

    #[test]
    fn capture_write_restore_round_trip() {
        let path = format!(r"{BASE}\roundtrip{}", std::process::id());
        let before = capture(Hive::Hkcu, &path, "v").unwrap();
        assert_eq!(before.value, None);
        write(&Snapshot { value: Some(Raw::dword(7)), ..before.clone() }).unwrap();
        assert_eq!(read_dword(Hive::Hkcu, &path, "v"), Some(7));
        write(&before).unwrap();
        assert_eq!(read(Hive::Hkcu, &path, "v").unwrap(), None);
        delete_tree(Hive::Hkcu, &path).unwrap();
    }

    #[test]
    fn tree_export_import() {
        let path = format!(r"{BASE}\tree{}", std::process::id());
        for (sub, val) in [("", Raw::string("çay")), (r"\a\b", Raw { kind: 3, bytes: vec![1, 2, 3] })] {
            write(&Snapshot { hive: Hive::Hkcu, path: format!("{path}{sub}"), name: "x".into(), value: Some(val) })
                .unwrap();
        }
        let tree = export_tree(Hive::Hkcu, &path).unwrap();
        delete_tree(Hive::Hkcu, &path).unwrap();
        assert!(export_tree(Hive::Hkcu, &path).is_err());
        import_tree(Hive::Hkcu, &tree).unwrap();
        assert_eq!(export_tree(Hive::Hkcu, &path).unwrap(), tree);
        delete_tree(Hive::Hkcu, &path).unwrap();
    }

    #[test]
    fn root_branches_cannot_be_deleted() {
        assert!(matches!(delete_tree(Hive::Hkcu, "Software"), Err(Error::Blocked(_))));
        assert!(matches!(delete_tree(Hive::Hkcu, r"Software\"), Err(Error::Blocked(_))));
    }
}
