use serde::{Deserialize, Serialize};

/// Errors cross the UI and the elevation pipe, so they carry a stable code the UI can translate.
#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum Error {
    #[error("administrator rights are required")]
    NeedsAdmin,
    #[error("the administrator prompt was declined")]
    ElevationDeclined,
    #[error("cancelled")]
    Cancelled,
    #[error("blocked for safety: {0}")]
    Blocked(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid request: {0}")]
    Invalid(String),
    /// Keys people use all the time, or keys that differ per keyboard.
    #[error("this shortcut is too common")]
    ShortcutWeak,
    /// The keys type this character.
    #[error("this shortcut types {0}")]
    ShortcutTypes(String),
    /// Who has it: one of our own names, or empty for another program.
    #[error("this shortcut is taken: {0}")]
    ShortcutTaken(String),
    #[error("i/o: {0}")]
    Io(String),
    #[error("windows: {0}")]
    Windows(String),
    #[error("command failed: {0}")]
    Command(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.raw_os_error() {
            Some(5) | Some(740) => Error::NeedsAdmin,
            Some(1223) => Error::ElevationDeclined,
            _ => Error::Io(e.to_string()),
        }
    }
}

impl From<windows::core::Error> for Error {
    fn from(e: windows::core::Error) -> Self {
        match e.code().0 as u32 {
            0x8007_0005 => Error::NeedsAdmin,
            0x8007_04C7 => Error::ElevationDeclined,
            _ => Error::Windows(e.message()),
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Invalid(e.to_string())
    }
}
