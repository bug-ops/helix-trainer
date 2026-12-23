//! User input handling
//!
//! Converts keyboard events into application messages based on current screen state.
//!
//! # Architecture
//!
//! Key-to-command mapping is handled by the state machine in
//! [`crate::helix::keys`]; this module holds the keymap overlay and key
//! resolution. The screen routing of raw key events lives in
//! [`crate::ui::key_dispatch`]. The Task and Arcade screens share one
//! interpretation of a key through `resolve`.

pub mod keymap;
pub(crate) mod resolve;
