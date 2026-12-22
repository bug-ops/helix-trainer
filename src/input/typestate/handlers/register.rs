//! `RegisterPending` and `RegisterOpPending` handlers
//!
//! Handles input after the `"` prefix for named-register-scoped clipboard
//! operations:
//! - `"` - select a register (waiting for the register character)
//! - `"{register}` - register selected (waiting for y/p/P/R/d/c or a macro key Q/q)
//! - `"{register}{count}` - a count for that command, as in `"a2p`
//!
//! Register scope is deliberately limited to the commands that can be
//! targeted at a *named* register via this `"<reg>` prefix (`y`, `p`, `P`,
//! `R`, `d`, `c`, `Q`, `q`); any other key cancels rather than executing a bare
//! command, keeping `"<reg><op>` an atomic 3-key sequence with no partial
//! side effects. `d` and `c` also read/write the *default* (unnamed)
//! register directly when invoked bare; routing them through this prefix
//! (e.g. `"_d`, `"_c`) is how the blackhole register
//! ([`Register::Blackhole`]) is reached, since it can't be addressed as the
//! default register.

use std::num::NonZeroUsize;

use crossterm::event::{KeyCode, KeyEvent};

use super::{
    InputHandler, KeyHandler,
    count::{append_digit, count_from_digit, with_pending_count},
};
use crate::helix::normal_command::{MacroOp, NormalCommand, RegisterOp};
use crate::helix::register::Register;
use crate::helix::simulator::InsertEntryCommand;
use crate::input::typestate::{
    handler_result::HandlerResult,
    input_state::InputState,
    key_mapping::Chord,
    state_types::{BaseState, RegisterOpPending, RegisterPending},
};

// ============================================================================
// RegisterPending handler (after '"')
// ============================================================================

impl InputHandler<RegisterPending> for KeyHandler {
    #[expect(
        clippy::match_same_arms,
        reason = "arms stay apart to document each case"
    )]
    fn handle_key(_state: &RegisterPending, key: KeyEvent) -> HandlerResult {
        match key.code {
            // Every character names a register; `Register` sorts out the special ones
            KeyCode::Char(c) => HandlerResult::Transition(InputState::RegisterOpPending {
                register: Register::from(c),
                count: None,
            }),
            // Escape - cancel
            KeyCode::Esc => HandlerResult::Cancel,
            // Other keys - cancel
            _ => HandlerResult::Cancel,
        }
    }
}

// ============================================================================
// RegisterOpPending handler (after '"{register}')
// ============================================================================

impl InputHandler<RegisterOpPending> for KeyHandler {
    fn handle_key(state: &RegisterOpPending, key: KeyEvent) -> HandlerResult {
        // Helix drops the pending register and runs the chord as its own command
        if Chord::of(key.modifiers) != Chord::Plain {
            return match KeyHandler::handle_key(&BaseState, key) {
                HandlerResult::Stay => HandlerResult::Cancel,
                other => with_pending_count(state.count, other),
            };
        }
        let result = match key.code {
            KeyCode::Char(c @ '0'..='9')
                if let Some(count) = state
                    .count
                    .map(|count| append_digit(count, c))
                    .or_else(|| count_from_digit(c)) =>
            {
                return HandlerResult::Transition(InputState::RegisterOpPending {
                    register: state.register,
                    count: Some(count),
                });
            }
            // Only y/p/P/R/d/c and the macro keys are register-scoped in this trainer
            KeyCode::Char('Q') => {
                HandlerResult::Execute(NormalCommand::Macro(MacroOp::ToggleRecording {
                    register: state.register,
                }))
            }
            KeyCode::Char('q') => HandlerResult::Execute(NormalCommand::Macro(MacroOp::Replay {
                register: state.register,
                count: None,
            })),
            KeyCode::Char('c') => {
                HandlerResult::Execute(NormalCommand::InsertEntry(InsertEntryCommand::Change {
                    register: state.register,
                    count: NonZeroUsize::MIN,
                }))
            }
            KeyCode::Char(op) if let Some(op) = RegisterOp::from_key(op) => {
                HandlerResult::Execute(NormalCommand::Register {
                    register: state.register,
                    op,
                })
            }
            // Any other key - cancel (including Escape)
            _ => HandlerResult::Cancel,
        };
        with_pending_count(state.count, result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    use crate::testing::normal;

    fn key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn register_pending_transitions_to_op_pending() {
        let result = KeyHandler::handle_key(&RegisterPending, key('a'));
        assert_eq!(
            result,
            HandlerResult::Transition(InputState::RegisterOpPending {
                register: Register::from('a'),
                count: None,
            })
        );
    }

    #[test]
    fn register_pending_escape_cancels() {
        let result = KeyHandler::handle_key(
            &RegisterPending,
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert_eq!(result, HandlerResult::Cancel);
    }

    #[test]
    fn register_op_pending_accepts_yank() {
        let state = RegisterOpPending {
            register: Register::from('a'),
            count: None,
        };
        let result = KeyHandler::handle_key(&state, key('y'));
        assert_eq!(result, HandlerResult::Execute(normal("\"ay")));
    }

    #[test]
    fn register_op_pending_accepts_paste_after_before_and_replace() {
        let state = RegisterOpPending {
            register: Register::from('b'),
            count: None,
        };
        assert_eq!(
            KeyHandler::handle_key(&state, key('p')),
            HandlerResult::Execute(normal("\"bp"))
        );
        assert_eq!(
            KeyHandler::handle_key(&state, key('P')),
            HandlerResult::Execute(normal("\"bP"))
        );
        assert_eq!(
            KeyHandler::handle_key(&state, key('R')),
            HandlerResult::Execute(normal("\"bR"))
        );
    }

    #[test]
    fn register_op_pending_accepts_delete_and_change() {
        let state = RegisterOpPending {
            register: Register::from('a'),
            count: None,
        };
        assert_eq!(
            KeyHandler::handle_key(&state, key('d')),
            HandlerResult::Execute(normal("\"ad"))
        );
        assert_eq!(
            KeyHandler::handle_key(&state, key('c')),
            HandlerResult::Execute(normal("\"ac"))
        );
    }

    #[test]
    fn register_op_pending_accepts_blackhole_register_delete_and_change() {
        let state = RegisterOpPending {
            register: Register::from('_'),
            count: None,
        };
        assert_eq!(
            KeyHandler::handle_key(&state, key('d')),
            HandlerResult::Execute(normal("\"_d"))
        );
        assert_eq!(
            KeyHandler::handle_key(&state, key('c')),
            HandlerResult::Execute(normal("\"_c"))
        );
    }

    #[test]
    fn register_op_pending_accepts_the_macro_keys_with_a_count() {
        let state = RegisterOpPending {
            register: Register::from('a'),
            count: None,
        };
        assert_eq!(
            KeyHandler::handle_key(&state, key('Q')),
            HandlerResult::Execute(normal("\"aQ"))
        );
        let counted = RegisterOpPending {
            register: Register::from('a'),
            count: NonZeroUsize::new(3),
        };
        assert_eq!(
            KeyHandler::handle_key(&counted, key('q')),
            HandlerResult::Execute(normal("\"a3q"))
        );
    }

    #[test]
    fn register_op_pending_rejects_out_of_scope_operator() {
        let state = RegisterOpPending {
            register: Register::from('a'),
            count: None,
        };
        assert_eq!(
            KeyHandler::handle_key(&state, key('x')),
            HandlerResult::Cancel
        );
    }

    fn modified(c: char, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), modifiers)
    }

    #[test]
    fn register_op_pending_runs_ctrl_key_as_its_own_command_and_drops_register() {
        let state = RegisterOpPending {
            register: Register::from('a'),
            count: None,
        };
        for c in ['c', 'b', 'f', 'u', 'd', 'r'] {
            let key = modified(c, KeyModifiers::CONTROL);
            assert_eq!(
                KeyHandler::handle_key(&state, key),
                KeyHandler::handle_key(&BaseState, key),
                "Ctrl-{c}"
            );
        }
        assert_eq!(
            KeyHandler::handle_key(&state, modified('d', KeyModifiers::CONTROL)),
            HandlerResult::Execute(normal("Ctrl-d"))
        );
    }

    #[test]
    fn register_op_pending_cancels_unbound_ctrl_key() {
        let state = RegisterOpPending {
            register: Register::from('a'),
            count: None,
        };
        assert_eq!(
            KeyHandler::handle_key(&state, modified('x', KeyModifiers::CONTROL)),
            HandlerResult::Cancel
        );
    }

    #[test]
    fn register_op_pending_runs_alt_key_as_its_own_command() {
        let state = RegisterOpPending {
            register: Register::from('a'),
            count: None,
        };
        let key = modified('c', KeyModifiers::ALT);
        assert_eq!(
            KeyHandler::handle_key(&state, key),
            KeyHandler::handle_key(&BaseState, key)
        );
        assert_ne!(
            KeyHandler::handle_key(&state, key),
            HandlerResult::Execute(normal("\"ac"))
        );
    }

    #[test]
    fn register_op_pending_escape_cancels() {
        let state = RegisterOpPending {
            register: Register::from('a'),
            count: None,
        };
        let result =
            KeyHandler::handle_key(&state, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(result, HandlerResult::Cancel);
    }
}
