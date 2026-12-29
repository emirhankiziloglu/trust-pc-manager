//! Windows maintenance engine of TRust PC Manager.
//!
//! Scans never change anything. Everything that deletes a file goes through [`safety::Guard`],
//! everything that changes a setting captures the previous value first.
#![cfg(windows)]

pub mod advice;
pub mod apps;
pub mod audio;
pub mod background;
pub mod booster;
pub mod catalog;
pub mod changes;
pub mod cleaner;
pub mod cmd;
pub mod colors;
pub mod dev;
pub mod disk;
pub mod display;
pub mod dupes;
pub mod elevate;
pub mod error;
pub mod frames;
pub mod gaming;
pub mod hotkeys;
pub mod hud;
pub mod icons;
pub mod journal;
pub mod leftovers;
pub mod library;
pub mod monitor;
pub mod network;
pub mod ops;
pub mod passwords;
pub mod picker;
pub mod power;
pub mod privacy;
pub mod recycle;
pub mod registry;
pub mod repair;
pub mod restore_point;
pub mod safety;
pub mod scan;
pub mod schedule;
pub mod screenshot;
pub mod sensors;
pub mod services;
pub mod sessions;
pub mod settings;
pub mod startup;
pub mod tuning;
pub mod typing;
pub mod util;
pub mod winget;

pub use error::{Error, Result};
pub use util::Ctx;
