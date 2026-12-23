//! `TextObject` handlers - handles text object selection after 'ma'/'mi'
//!
//! Processes text object types like 'w' (word), '(' (parentheses), etc.

use std::num::NonZeroUsize;

use crossterm::event::{KeyCode, KeyEvent};

use super::count::with_pending_count;
use super::{InputHandler, KeyHandler};
use crate::helix::normal_command::{NormalCommand, TextObjectScope};
use crate::input::typestate::{
    handler_result::HandlerResult,
    state_types::{TextObjectAroundPending, TextObjectInsidePending},
};

/// The key after `ma` / `mi` names the object. As in `hx`, a character that is
/// not an ASCII letter or digit names the pair made of it; a letter or digit
/// with no object of its own only cancels the sequence.
fn handle_object_key(
    scope: TextObjectScope,
    count: Option<NonZeroUsize>,
    key: KeyEvent,
) -> HandlerResult {
    match key.code {
        // `m` is the closest surrounding pair
        KeyCode::Char(c) if matches!(c, 'w' | 'W' | 'p' | 'm') || !c.is_ascii_alphanumeric() => {
            with_pending_count(
                count,
                HandlerResult::Execute(NormalCommand::TextObject {
                    scope,
                    object: c,
                    count: None,
                }),
            )
        }
        _ => HandlerResult::Cancel,
    }
}

impl InputHandler<TextObjectAroundPending> for KeyHandler {
    fn handle_key(state: &TextObjectAroundPending, key: KeyEvent) -> HandlerResult {
        handle_object_key(TextObjectScope::Around, state.count, key)
    }
}

impl InputHandler<TextObjectInsidePending> for KeyHandler {
    fn handle_key(state: &TextObjectInsidePending, key: KeyEvent) -> HandlerResult {
        handle_object_key(TextObjectScope::Inside, state.count, key)
    }
}
