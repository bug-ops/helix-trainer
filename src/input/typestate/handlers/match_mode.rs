//! `MatchPending` and surround handlers
//!
//! Handles input after 'm' prefix for match/surround commands:
//! - 'mm' - match brackets
//! - 'ms' - surround add
//! - 'md' - surround delete
//! - 'mr' - surround replace
//! - 'ma' - text object around
//! - 'mi' - text object inside

use crossterm::event::{KeyCode, KeyEvent};

use crate::grammar::commands::CMD_MATCH_BRACKETS;

use super::count::with_pending_count;
use super::{InputHandler, KeyHandler, execute_registered};
use crate::helix::normal_command::{NormalCommand, SurroundOp};
use crate::input::typestate::{
    handler_result::HandlerResult,
    input_state::InputState,
    state_types::{
        MatchPending, SurroundAddPending, SurroundDeletePending, SurroundReplaceFromPending,
        SurroundReplaceToPending,
    },
};

// ============================================================================
// MatchPending handler (after 'm')
// ============================================================================

impl InputHandler<MatchPending> for KeyHandler {
    #[expect(
        clippy::match_same_arms,
        reason = "arms stay apart to document each case"
    )]
    fn handle_key(state: &MatchPending, key: KeyEvent) -> HandlerResult {
        let count = state.count;
        match key.code {
            // 'mm' - match brackets
            KeyCode::Char('m') => with_pending_count(count, execute_registered(CMD_MATCH_BRACKETS)),
            // 'ms' - surround add (transition to SurroundAddPending)
            KeyCode::Char('s') => HandlerResult::Transition(InputState::SurroundAddPending),
            // 'md' - surround delete (transition to SurroundDeletePending)
            KeyCode::Char('d') => {
                HandlerResult::Transition(InputState::SurroundDeletePending { count })
            }
            // 'mr' - surround replace (transition to SurroundReplaceFromPending)
            KeyCode::Char('r') => {
                HandlerResult::Transition(InputState::SurroundReplaceFromPending { count })
            }
            // 'ma' - text object around (transition to TextObjectAroundPending)
            KeyCode::Char('a') => {
                HandlerResult::Transition(InputState::TextObjectAroundPending { count })
            }
            // 'mi' - text object inside (transition to TextObjectInsidePending)
            KeyCode::Char('i') => {
                HandlerResult::Transition(InputState::TextObjectInsidePending { count })
            }
            // Escape - cancel
            KeyCode::Esc => HandlerResult::Cancel,
            // Invalid second key - cancel
            _ => HandlerResult::Cancel,
        }
    }
}

// ============================================================================
// SurroundAddPending handler (after 'ms')
// ============================================================================

impl InputHandler<SurroundAddPending> for KeyHandler {
    #[expect(
        clippy::match_same_arms,
        reason = "arms stay apart to document each case"
    )]
    fn handle_key(_state: &SurroundAddPending, key: KeyEvent) -> HandlerResult {
        match key.code {
            // Accept any printable character for surrounding
            KeyCode::Char(c) => HandlerResult::Execute(NormalCommand::Surround(SurroundOp::Add(c))),
            // Escape - cancel
            KeyCode::Esc => HandlerResult::Cancel,
            // Other keys - cancel
            _ => HandlerResult::Cancel,
        }
    }
}

// ============================================================================
// SurroundDeletePending handler (after 'md')
// ============================================================================

impl InputHandler<SurroundDeletePending> for KeyHandler {
    #[expect(
        clippy::match_same_arms,
        reason = "arms stay apart to document each case"
    )]
    fn handle_key(state: &SurroundDeletePending, key: KeyEvent) -> HandlerResult {
        match key.code {
            // Accept any printable character for deletion target
            KeyCode::Char(c) => with_pending_count(
                state.count,
                HandlerResult::Execute(NormalCommand::Surround(SurroundOp::Delete {
                    pair: c,
                    count: None,
                })),
            ),
            // Escape - cancel
            KeyCode::Esc => HandlerResult::Cancel,
            // Other keys - cancel
            _ => HandlerResult::Cancel,
        }
    }
}

// ============================================================================
// SurroundReplaceFromPending handler (after 'mr')
// ============================================================================

impl InputHandler<SurroundReplaceFromPending> for KeyHandler {
    #[expect(
        clippy::match_same_arms,
        reason = "arms stay apart to document each case"
    )]
    fn handle_key(state: &SurroundReplaceFromPending, key: KeyEvent) -> HandlerResult {
        match key.code {
            // Accept any printable character as "from" character
            KeyCode::Char(c) => HandlerResult::Transition(InputState::SurroundReplaceToPending {
                from_char: c,
                count: state.count,
            }),
            // Escape - cancel
            KeyCode::Esc => HandlerResult::Cancel,
            // Other keys - cancel
            _ => HandlerResult::Cancel,
        }
    }
}

// ============================================================================
// SurroundReplaceToPending handler (after 'mr{from}')
// ============================================================================

impl InputHandler<SurroundReplaceToPending> for KeyHandler {
    #[expect(
        clippy::match_same_arms,
        reason = "arms stay apart to document each case"
    )]
    fn handle_key(state: &SurroundReplaceToPending, key: KeyEvent) -> HandlerResult {
        match key.code {
            // Accept any printable character as "to" character
            KeyCode::Char(c) => with_pending_count(
                state.count,
                HandlerResult::Execute(NormalCommand::Surround(SurroundOp::Replace {
                    from: state.from_char,
                    to: c,
                    count: None,
                })),
            ),
            // Escape - cancel
            KeyCode::Esc => HandlerResult::Cancel,
            // Other keys - cancel
            _ => HandlerResult::Cancel,
        }
    }
}
