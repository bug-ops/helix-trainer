//! Typestate-based input handling for compile-time safe state transitions
//!
//! This module implements the typestate pattern for input handling, providing
//! compile-time guarantees about which mode the editor is in and what kind of
//! input is expected.
//!
//! # Architecture
//!
//! The system uses zero-sized marker types to encode input state:
//!
//! ```text
//! BaseState        -> GotoPending (after 'g')
//!                  -> ViewPending (after 'z')
//!                  -> MatchPending (after 'm')
//!                  -> FindCharPending (after 'f'/'F'/'t'/'T')
//!                  -> ReplaceCharPending (after 'r')
//!                  -> CountPending (after digit 1-9)
//!                  -> RegexPromptPending (after 's'/'S'/'/')
//!
//! GotoPending      -> BaseState (after 'g'/'h'/'l'/'s'/'e' or cancel)
//! ViewPending      -> BaseState (after 'z'/'t'/'b'/'m'/'j'/'k' or cancel)
//! MatchPending     -> BaseState (after 'm' or cancel)
//! FindCharPending  -> BaseState (after any char or cancel)
//! ReplaceCharPending -> BaseState (after any char or cancel)
//! CountPending     -> BaseState (after command char or cancel)
//!                  -> CountedGotoPending (after 'g') / CountedFindCharPending (after 'f'/'F'/'t'/'T')
//!                  -> MatchPending (after 'm', the count kept up to the command)
//! ```
//!
//! # Example
//!
//! ```
//! use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
//! use helix_trainer::helix::keys::{HandlerResult, InputState, InputStateMachine};
//! use std::assert_matches;
//!
//! let mut state_machine = InputStateMachine::new();
//! assert!(state_machine.state().is_base());
//!
//! // Press 'g' - transition to GotoPending
//! state_machine.process_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
//! assert_eq!(state_machine.state(), &InputState::GotoPending);
//!
//! // Press 'g' again - complete "gg" command
//! let result = state_machine.process_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
//! assert_matches!(result, HandlerResult::Execute(_));
//! assert!(state_machine.state().is_base());
//! ```

mod context;
pub mod handler_result;
pub mod handlers;
pub mod input_state;
pub mod key_mapping;
pub mod macro_text;
pub mod state_machine;
pub mod state_types;

#[cfg(test)]
mod tests;

// Re-export public API
pub use context::KeyContext;
pub use handler_result::HandlerResult;
pub use handlers::{InputHandler, KeyHandler};
pub use input_state::{InputState, KeyRule};
pub use key_mapping::{
    Chord, ctrl_command, handle_insert_mode_input, map_key_to_helix_command, normalize_key_event,
    parse_helix_key_string,
};
pub use state_machine::{InputStateMachine, RegisterPreview, SurroundPreview};
pub use state_types::{
    BaseState, CommandLinePending, CountPending, CountedFindCharPending, CountedGotoPending,
    CountedUnmatchedNextPending, CountedUnmatchedPrevPending, FindCharPending, GotoPending,
    HandlerState, MatchPending, RegexPromptPending, RegisterOpPending, RegisterPending,
    ReplaceCharPending, SurroundAddPending, SurroundDeletePending, SurroundReplaceFromPending,
    SurroundReplaceToPending, TextObjectAroundPending, TextObjectInsidePending,
    UnmatchedNextPending, UnmatchedPrevPending, ViewPending,
};
