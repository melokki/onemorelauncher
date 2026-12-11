//! GUI-independent contracts for native One More Launcher plugins.
//! No process spawning, network access, OS integrations or async runtime.
//! A manifest is a declaration, not a sandbox or proof of provenance.

pub mod framing;
pub mod manifest;
pub mod presentation;
pub mod protocol;
pub mod settings;
pub mod terminal;

pub const PROTOCOL_VERSION: u32 = 1;
