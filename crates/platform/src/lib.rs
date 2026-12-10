//! Desktop activation and single-instance transport. No GUI dependencies.

pub mod ipc;
pub mod icons;
pub mod manager;
pub mod tray;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{Hotkey, HotkeyTarget};
#[cfg(target_os = "macos")]
pub mod window_shape;

pub use oml_ipc::Command;

pub mod applications;
