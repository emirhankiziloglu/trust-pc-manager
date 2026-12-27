//! Passwords that a shortcut types. The file is encrypted by Windows for this user account (DPAPI).
//!
//! It is read again for every use, so no password stays in memory while the app waits in the tray.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_RETURN, VK_TAB};
use windows::core::PCWSTR;
use zeroize::{Zeroize, Zeroizing};

use crate::hotkeys::Shortcut;
use crate::typing::Step;
use crate::util::{data_dir, now_ms, write_atomic};
use crate::{Error, Result};

#[derive(Clone, Serialize, Deserialize)]
pub struct Password {
    /// Empty for a new one.
    pub id: String,
    pub name: String,
    pub username: String,
    /// Never part of the list. `None` when saving keeps the stored one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<Zeroizing<String>>,
    pub shortcut: Shortcut,
    /// Type the user name and Tab first.
    pub with_username: bool,
    /// Press Enter at the end.
    pub enter: bool,
}

impl Password {
    pub fn steps(&self) -> Vec<Step<'_>> {
        let mut steps = vec![];
        if self.with_username && !self.username.is_empty() {
            steps.extend([Step::Text(&self.username), Step::Key(VK_TAB)]);
        }
        steps.extend(self.secret.as_ref().map(|s| Step::Text(s)));
        if self.enter {
            steps.push(Step::Key(VK_RETURN));
        }
        steps
    }
}

pub struct Vault(PathBuf);

impl Default for Vault {
    fn default() -> Self {
        Self(data_dir().join("passwords.dat"))
    }
}

/// One change at a time: each reads the file, changes it and writes it back.
static WRITING: Mutex<()> = Mutex::new(());

impl Vault {
    /// A file that cannot be decrypted is an error, never an empty list: saving would overwrite it.
    fn load(&self) -> Result<Vec<Password>> {
        match std::fs::read(&self.0) {
            Ok(b) => Ok(serde_json::from_slice(&unprotect(&b)?)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e.into()),
        }
    }
    fn store(&self, all: &[Password]) -> Result<()> {
        write_atomic(&self.0, &protect(&Zeroizing::new(serde_json::to_vec(all)?))?)
    }

    /// Everything but the passwords themselves.
    pub fn list(&self) -> Result<Vec<Password>> {
        Ok(self.load()?.into_iter().map(|p| Password { secret: None, ..p }).collect())
    }
    pub fn get(&self, id: &str) -> Result<Password> {
        self.load()?.into_iter().find(|p| p.id == id).ok_or_else(|| Error::NotFound("password".into()))
    }

    /// Adds or replaces. `claim` gets the new list and may still refuse it before anything is written.
    pub fn save(&self, mut new: Password, claim: impl FnOnce(&str, &[Password]) -> Result<()>) -> Result<()> {
        let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.load()?;
        new.name = new.name.trim().into();
        new.username = new.username.trim().into();
        new.secret = new.secret.filter(|s| !s.is_empty());
        if new.name.is_empty() {
            return Err(Error::Invalid("name".into()));
        }
        new.shortcut.check()?;
        if let Some(other) = all.iter().find(|p| p.id != new.id && p.shortcut == new.shortcut) {
            return Err(Error::ShortcutTaken(other.name.clone()));
        }
        let id = if new.id.is_empty() { now_ms().to_string() } else { new.id.clone() };
        if new.id.is_empty() {
            new.id = id.clone();
            all.push(new);
        } else {
            let old = all.iter_mut().find(|p| p.id == id).ok_or_else(|| Error::NotFound("password".into()))?;
            new.secret = new.secret.or_else(|| old.secret.take());
            *old = new;
        }
        if all.iter().any(|p| p.id == id && p.secret.is_none()) {
            return Err(Error::Invalid("password".into()));
        }
        claim(&id, &all)?;
        self.store(&all)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.load()?;
        all.retain(|p| p.id != id);
        self.store(&all)
    }
}

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() }
}

/// Copies what Windows allocated, then wipes and frees it.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        copy
    }
}

fn protect(data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(&blob(data), PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)?;
        Ok(take(out))
    }
}

fn unprotect(data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&blob(data), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)?;
        Ok(take(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn password(id: &str, name: &str, secret: Option<&str>, vk: u16) -> Password {
        Password {
            id: id.into(),
            name: name.into(),
            username: "emir".into(),
            secret: secret.map(|s| Zeroizing::new(s.into())),
            shortcut: Shortcut { ctrl: true, alt: false, shift: true, win: false, vk },
            with_username: true,
            enter: false,
        }
    }

    #[test]
    fn saves_encrypted_and_keeps_the_password_on_edit() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault(dir.path().join("p.dat"));
        v.save(password("", "Mail", Some("gizli-şifre"), 0x31), |_, _| Ok(())).unwrap();
        let raw = std::fs::read(&v.0).unwrap();
        assert!(!raw.windows(5).any(|w| w == b"gizli" || w == b"Mail\""));

        let listed = v.list().unwrap();
        assert!(listed[0].secret.is_none());
        assert!(!serde_json::to_string(&listed).unwrap().contains("secret"));

        v.save(password(&listed[0].id, "Posta", None, 0x32), |_, _| Ok(())).unwrap();
        let p = v.get(&listed[0].id).unwrap();
        assert_eq!((p.name.as_str(), p.secret.as_ref().unwrap().as_str()), ("Posta", "gizli-şifre"));
        assert_eq!(p.steps().len(), 3);

        v.remove(&p.id).unwrap();
        assert!(v.list().unwrap().is_empty());
    }

    #[test]
    fn refuses_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault(dir.path().join("p.dat"));
        assert!(v.save(password("", "A", None, 0x31), |_, _| Ok(())).is_err());
        assert!(v.save(password("", "A", Some("x"), 0x31), |_, _| Err(Error::Cancelled)).is_err());
        assert!(!v.0.exists());
        v.save(password("", "A", Some("x"), 0x31), |_, _| Ok(())).unwrap();
        assert_eq!(v.save(password("", "B", Some("y"), 0x31), |_, _| Ok(())), Err(Error::ShortcutTaken("A".into())));
    }

    #[test]
    fn a_damaged_file_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let v = Vault(dir.path().join("p.dat"));
        std::fs::write(&v.0, b"damaged").unwrap();
        assert!(v.save(password("", "A", Some("x"), 0x31), |_, _| Ok(())).is_err());
        assert_eq!(std::fs::read(&v.0).unwrap(), b"damaged");
    }
}
