//! Windows maintenance engine of TRust PC Manager.
//!
//! Scans never change anything. Everything that deletes a file goes through [`safety::Guard`],
//! everything that changes a setting captures the previous value first.
#![cfg(windows)]

pub mod apps;
pub mod cleaner;
pub mod cmd;
pub mod dev;
pub mod disk;
pub mod dupes;
pub mod elevate;
pub mod error;
pub mod gaming;
pub mod hotkeys;
pub mod icons;
pub mod journal;
pub mod leftovers;
pub mod monitor;
pub mod ops;
pub mod passwords;
pub mod power;
pub mod privacy;
pub mod recycle;
pub mod registry;
pub mod repair;
pub mod restore_point;
pub mod safety;
pub mod scan;
pub mod screenshot;
pub mod schedule;
pub mod services;
pub mod settings;
pub mod startup;
pub mod typing;
pub mod util;
pub mod winget;

pub use error::{Error, Result};
pub use util::Ctx;
