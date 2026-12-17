//! `TextObject` handlers - handles text object selection after 'ma'/'mi'
//!
//! Processes text object types like 'w' (word), '(' (parentheses), etc.

use crossterm::event::{KeyCode, KeyEvent};

use super::{InputHandler, KeyHandler};
use crate::helix::normal_command::{NormalCommand, TextObjectScope};
use crate::input::typestate::{
    handler_result::HandlerResult,
    state_types::{TextObjectAroundPending, TextObjectInsidePending},
};

/// The key after `ma` / `mi` names the object; anything else cancels the sequence.
fn handle_object_key(scope: TextObjectScope, key: KeyEvent) -> HandlerResult {
    match key.code {
        // `m` is the closest surrounding pair
        KeyCode::Char(
            c @ ('w' | 'W' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"' | '\'' | '`' | 'p'
            | 'm'),
        ) => HandlerResult::Execute(NormalCommand::TextObject { scope, object: c }),
        _ => HandlerResult::Cancel,
    }
}

impl InputHandler<TextObjectAroundPending> for KeyHandler {
    fn handle_key(_state: &TextObjectAroundPending, key: KeyEvent) -> HandlerResult {
        handle_object_key(TextObjectScope::Around, key)
    }
}

impl InputHandler<TextObjectInsidePending> for KeyHandler {
    fn handle_key(_state: &TextObjectInsidePending, key: KeyEvent) -> HandlerResult {
        handle_object_key(TextObjectScope::Inside, key)
    }
}
