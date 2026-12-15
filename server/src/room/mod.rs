//! Realtime core: one actor per live room, driven by a pure state machine.

pub mod actor;
pub mod protocol;
pub mod registry;
pub mod state;
pub mod ws;
