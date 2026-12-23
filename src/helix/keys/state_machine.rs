//! Input state machine for runtime state management
//!
//! The `InputStateMachine` provides a runtime wrapper around the typestate pattern,
//! allowing dynamic dispatch of key events to the appropriate handler.

use std::num::NonZeroUsize;

use crossterm::event::KeyEvent;

use super::handler_result::HandlerResult;
use super::handlers::{InputHandler, KeyHandler};
use super::input_state::InputState;
use super::state_types::{
    BaseState, CommandLinePending, CountPending, CountedFindCharPending, CountedGotoPending,
    CountedUnmatchedNextPending, CountedUnmatchedPrevPending, FindCharPending, GotoPending,
    MatchPending, RegexPromptPending, RegisterOpPending, RegisterPending, ReplaceCharPending,
    SurroundAddPending, SurroundDeletePending, SurroundReplaceFromPending,
    SurroundReplaceToPending, TextObjectAroundPending, TextObjectInsidePending,
    UnmatchedNextPending, UnmatchedPrevPending, ViewPending,
};
use crate::helix::error::SimulatorError;
use crate::helix::normal_command::NormalCommand;
use crate::helix::register::Register;

/// State machine for input handling
///
/// Manages the current input state and dispatches key events to the appropriate
/// handler based on the current state.
#[derive(Debug, Clone, Default)]
pub struct InputStateMachine {
    state: InputState,
}

impl InputStateMachine {
    /// Create a new state machine in base state
    pub fn new() -> Self {
        Self {
            state: InputState::Base,
        }
    }

    /// Get the current state
    pub fn state(&self) -> &InputState {
        &self.state
    }

    /// Reset to base state
    pub fn reset(&mut self) {
        self.state = InputState::Base;
    }

    /// Process a key event and return the result
    ///
    /// Updates internal state based on the result.
    pub fn process_key(&mut self, key: KeyEvent) -> HandlerResult {
        let result = match &self.state {
            InputState::Base => KeyHandler::handle_key(&BaseState, key),
            InputState::GotoPending => KeyHandler::handle_key(&GotoPending, key),
            InputState::ViewPending => KeyHandler::handle_key(&ViewPending, key),
            InputState::MatchPending { count } => {
                KeyHandler::handle_key(&MatchPending { count: *count }, key)
            }
            InputState::SurroundAddPending => KeyHandler::handle_key(&SurroundAddPending, key),
            InputState::SurroundDeletePending { count } => {
                KeyHandler::handle_key(&SurroundDeletePending { count: *count }, key)
            }
            InputState::SurroundReplaceFromPending { count } => {
                KeyHandler::handle_key(&SurroundReplaceFromPending { count: *count }, key)
            }
            InputState::SurroundReplaceToPending { from_char, count } => KeyHandler::handle_key(
                &SurroundReplaceToPending {
                    from_char: *from_char,
                    count: *count,
                },
                key,
            ),
            InputState::TextObjectAroundPending { count } => {
                KeyHandler::handle_key(&TextObjectAroundPending { count: *count }, key)
            }
            InputState::TextObjectInsidePending { count } => {
                KeyHandler::handle_key(&TextObjectInsidePending { count: *count }, key)
            }
            InputState::FindCharPending { motion } => {
                KeyHandler::handle_key(&FindCharPending { motion: *motion }, key)
            }
            InputState::CountedFindCharPending { motion, count } => KeyHandler::handle_key(
                &CountedFindCharPending {
                    motion: *motion,
                    count: *count,
                },
                key,
            ),
            InputState::CountedGotoPending { count } => {
                KeyHandler::handle_key(&CountedGotoPending { count: *count }, key)
            }
            InputState::ReplaceCharPending => KeyHandler::handle_key(&ReplaceCharPending, key),
            InputState::RegisterPending => KeyHandler::handle_key(&RegisterPending, key),
            InputState::RegisterOpPending { register, count } => KeyHandler::handle_key(
                &RegisterOpPending {
                    register: *register,
                    count: *count,
                },
                key,
            ),
            InputState::CommandLinePending { buffer } => KeyHandler::handle_key(
                &CommandLinePending {
                    buffer: buffer.clone(),
                },
                key,
            ),
            InputState::RegexPromptPending { kind, buffer } => KeyHandler::handle_key(
                &RegexPromptPending {
                    kind: *kind,
                    buffer: buffer.clone(),
                },
                key,
            ),
            InputState::CountPending { count } => {
                KeyHandler::handle_key(&CountPending { count: *count }, key)
            }
            InputState::UnmatchedPrevPending => KeyHandler::handle_key(&UnmatchedPrevPending, key),
            InputState::UnmatchedNextPending => KeyHandler::handle_key(&UnmatchedNextPending, key),
            InputState::CountedUnmatchedPrevPending { count } => {
                KeyHandler::handle_key(&CountedUnmatchedPrevPending { count: *count }, key)
            }
            InputState::CountedUnmatchedNextPending { count } => {
                KeyHandler::handle_key(&CountedUnmatchedNextPending { count: *count }, key)
            }
        };

        // Update state based on result - move values instead of cloning
        match result {
            HandlerResult::Stay => HandlerResult::Stay,
            HandlerResult::Transition(new_state) => {
                // Return the state variant for the caller, store a fresh copy in self
                let result_state = new_state.clone();
                self.state = new_state;
                HandlerResult::Transition(result_state)
            }
            HandlerResult::Execute(cmd) => {
                self.state = InputState::Base;
                HandlerResult::Execute(cmd)
            }
            HandlerResult::Cancel => {
                self.state = InputState::Base;
                HandlerResult::Cancel
            }
        }
    }

    /// Leave a pending `mr<from>` whose pair `check` rejects, as `hx` does, so the next key
    /// starts a new command. Every other state is left alone.
    ///
    /// Call it after a key that transitioned. `check` receives `<from>` and the number of pairs
    /// to go out.
    ///
    /// # Errors
    ///
    /// The error of `check`, after the machine went back to the base state.
    ///
    /// # Examples
    ///
    /// ```
    /// use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    /// use helix_trainer::helix::error::SimulatorError;
    /// use helix_trainer::helix::keys::InputStateMachine;
    ///
    /// let mut machine = InputStateMachine::new();
    /// for c in ['m', 'r', '('] {
    ///     machine.process_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    /// }
    ///
    /// let rejected = machine.end_unmatched_replace(|_, _| Err(SimulatorError::InvalidMacro));
    ///
    /// assert!(rejected.is_err());
    /// assert!(machine.state().is_base());
    /// ```
    pub fn end_unmatched_replace(
        &mut self,
        check: impl FnOnce(char, NonZeroUsize) -> Result<(), SimulatorError>,
    ) -> Result<(), SimulatorError> {
        let InputState::SurroundReplaceToPending { from_char, count } = self.state else {
            return Ok(());
        };
        check(from_char, count.unwrap_or(NonZeroUsize::MIN)).inspect_err(|_| self.reset())
    }

    /// Check if waiting for character input
    pub fn is_waiting_for_char(&self) -> bool {
        self.state.is_waiting_for_char()
    }

    /// Check if in a prefix state (waiting for more input)
    pub fn is_prefix_state(&self) -> bool {
        self.state.is_prefix_state()
    }

    /// Get current count if in count pending state
    pub fn pending_count(&self) -> Option<usize> {
        match &self.state {
            InputState::CountPending { count } => Some(count.get()),
            _ => None,
        }
    }

    /// Get the pending surround replace "from" char if in that state
    ///
    /// Returns Some(char) when waiting for the "to" character in surround replace,
    /// used to preview which brackets will be replaced.
    pub fn pending_surround_replace_char(&self) -> Option<char> {
        match &self.state {
            InputState::SurroundReplaceToPending { from_char, .. } => Some(*from_char),
            _ => None,
        }
    }

    /// Get info about a pending register-select sequence, for UI feedback.
    ///
    /// Returns `None` outside of `"`/`"<reg>` input.
    pub fn pending_register(&self) -> Option<RegisterPreview> {
        match &self.state {
            InputState::RegisterPending => Some(RegisterPreview::SelectingRegister),
            InputState::RegisterOpPending { register, .. } => {
                Some(RegisterPreview::AwaitingOperator(*register))
            }
            _ => None,
        }
    }

    /// Get the in-progress `:`-prefixed command-line buffer, if pending.
    ///
    /// Returns the text typed after the colon (not including the colon
    /// itself), for rendering a live prompt line.
    pub fn pending_command_line(&self) -> Option<&str> {
        match &self.state {
            InputState::CommandLinePending { buffer } => Some(buffer.as_str()),
            _ => None,
        }
    }

    /// Attempt a multi-token keymap-overlay expansion via
    /// clone-and-commit-or-discard.
    ///
    /// `keys` must be the events of a canonical key sequence resolved by
    /// the keymap overlay (see `crate::input::keymap::CanonicalKeys::events`).
    /// Every key is replayed against a private clone of `self`; the
    /// clone is committed back into `self` only if every intermediate
    /// key transitions and the final key executes. On any other
    /// outcome — a `Cancel`/`Stay`, or a `Transition` on the final key — `self` is left completely untouched and
    /// `None` is returned.
    ///
    /// Only meant for multi-token expansions: a single-token target that
    /// itself lands on a further-pending state (e.g. a remap to
    /// `find_next_char`) is dispatched directly by the caller instead,
    /// bypassing this method entirely (see the design decision record,
    /// S6 rule 3) — the registry never produces a multi-token canonical
    /// sequence whose final token is itself a prefix, so this method's
    /// stricter "final token must execute" contract holds for every real
    /// input it's actually called with.
    ///
    /// Debug-asserts that `self` is in `Base` before dispatching: the
    /// keymap overlay only ever produces a multi-token expansion for a
    /// `Base`-context lookup (see the design decision record), so this
    /// would catch a caller wiring bug, not user input.
    pub fn apply_canonical_expansion(&mut self, keys: &[KeyEvent]) -> Option<NormalCommand> {
        debug_assert!(
            self.state.is_base(),
            "multi-token keymap expansion applied outside Base context"
        );
        let last = keys.len().checked_sub(1)?;
        let mut clone = self.clone();
        for (i, &key_event) in keys.iter().enumerate() {
            match clone.process_key(key_event) {
                HandlerResult::Execute(command) if i == last => {
                    *self = clone;
                    return Some(command);
                }
                HandlerResult::Transition(_) if i != last => {}
                _ => return None,
            }
        }
        None
    }

    /// Get the in-progress `s`/`S`/`/` regex prompt buffer, if pending.
    ///
    /// Returns the command kind and the pattern typed so far (not including
    /// the leading 's'/'S'/'/'), for rendering a live prompt line.
    pub fn pending_regex_prompt(&self) -> Option<(crate::helix::normal_command::PromptKind, &str)> {
        match &self.state {
            InputState::RegexPromptPending { kind, buffer } => Some((*kind, buffer.as_str())),
            _ => None,
        }
    }

    /// Get a preview character for surround operations
    ///
    /// Returns Some(char) when in a state that should show bracket preview:
    /// - `SurroundReplaceToPending` - show brackets that will be replaced
    /// - `SurroundDeletePending` waiting for char - handled at input time
    ///
    /// Used for visual feedback in the editor.
    pub fn pending_surround_preview(&self) -> Option<SurroundPreview> {
        match &self.state {
            InputState::SurroundReplaceToPending { from_char, .. } => {
                Some(SurroundPreview::Replace(*from_char))
            }
            _ => None,
        }
    }
}

/// Type of surround preview to display
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurroundPreview {
    /// Preview for surround replace - shows which brackets will be replaced
    Replace(char),
    /// Preview for surround delete - shows which brackets will be deleted
    Delete(char),
}

/// State of a pending named-register selection sequence, for UI feedback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterPreview {
    /// Waiting for the register character after `"`.
    SelectingRegister,
    /// Register selected; waiting for the operator (y/p/P/R/d/c).
    AwaitingOperator(Register),
}
