//! `CountPending` handler - handles count prefix building
//!
//! Accumulates digits and then applies the count to whatever the next key does in the
//! base state: a command carries it, a `g`, `[`, `]`, `m`, `f`, `F`, `t` or `T`
//! sequence keeps it through its later keys, and every other prefix or prompt ignores
//! it. A count never cancels a command and never lets its keys leak into another one.
//! A count typed after a register name (`"a2p`) is built by the register handler.

use std::num::NonZeroUsize;

use crossterm::event::{KeyCode, KeyEvent};

use super::{InputHandler, KeyHandler};
use crate::helix::normal_command::NormalCommand;
use crate::input::typestate::{
    handler_result::HandlerResult,
    input_state::InputState,
    key_mapping::{Chord, normalize_key_event},
    state_types::{BaseState, CountPending},
};

/// Maximum count value to prevent overflow attacks and unreasonable values.
/// Equal to the largest count prefix the simulator accepts, so the input layer
/// can never emit a counted command the simulator rejects.
pub(crate) const MAX_COUNT: usize = crate::helix::registry::MAX_COUNT_PREFIX;

/// The count started by digit key `c`; `None` for `0` and non-digits, since a
/// count can never begin with `0`.
pub(crate) fn count_from_digit(c: char) -> Option<NonZeroUsize> {
    c.to_digit(10)
        .and_then(|digit| NonZeroUsize::new(digit as usize))
}

/// `count` with the digit `c` typed after it, clamped to [`MAX_COUNT`].
pub(super) fn append_digit(count: NonZeroUsize, c: char) -> NonZeroUsize {
    let digit = c.to_digit(10).map_or(0, |digit| digit as usize);
    let appended = count
        .get()
        .saturating_mul(10)
        .saturating_add(digit)
        .min(MAX_COUNT);
    NonZeroUsize::new(appended).unwrap_or(count)
}

/// What `result`, produced without a count, does after the count prefix `count`.
pub(super) fn apply_count(count: NonZeroUsize, result: HandlerResult) -> HandlerResult {
    match result {
        HandlerResult::Execute(command) => HandlerResult::Execute(command.with_count(count)),
        HandlerResult::Transition(next) => HandlerResult::Transition(match next {
            InputState::GotoPending => InputState::CountedGotoPending { count },
            InputState::FindCharPending { motion } => {
                InputState::CountedFindCharPending { motion, count }
            }
            InputState::UnmatchedPrevPending => InputState::CountedUnmatchedPrevPending { count },
            InputState::UnmatchedNextPending => InputState::CountedUnmatchedNextPending { count },
            InputState::MatchPending { .. } => InputState::MatchPending { count: Some(count) },
            other => other,
        }),
        // A key bound to nothing ends the count instead of keeping it for the next key
        HandlerResult::Stay | HandlerResult::Cancel => HandlerResult::Cancel,
    }
}

/// What `result` does when the count typed before its prefix is `count`.
pub(super) fn with_pending_count(
    count: Option<NonZeroUsize>,
    result: HandlerResult,
) -> HandlerResult {
    match count {
        Some(count) => apply_count(count, result),
        None => result,
    }
}

impl InputHandler<CountPending> for KeyHandler {
    fn handle_key(state: &CountPending, key: KeyEvent) -> HandlerResult {
        let key = normalize_key_event(key);
        match key.code {
            // More digits - continue building count
            KeyCode::Char(c @ '0'..='9') => HandlerResult::Transition(InputState::CountPending {
                count: append_digit(state.count, c),
            }),
            KeyCode::Esc => HandlerResult::Cancel,
            // Bare `G` is a no-op in the base state, so only the count gives it a command
            KeyCode::Char('G') if Chord::of(key.modifiers) == Chord::Plain => {
                HandlerResult::Execute(NormalCommand::GotoLine {
                    count: Some(state.count),
                })
            }
            _ => apply_count(state.count, KeyHandler::handle_key(&BaseState, key)),
        }
    }
}
