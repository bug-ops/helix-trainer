//! `ReplaceCharPending` handler - handles input after 'r'
//!
//! Waits for a character to replace with and produces the full command.

use crossterm::event::KeyEvent;

use super::{InputHandler, KeyHandler, argument_char};
use crate::helix::keys::{handler_result::HandlerResult, state_types::ReplaceCharPending};
use crate::helix::normal_command::NormalCommand;

impl InputHandler<ReplaceCharPending> for KeyHandler {
    fn handle_key(_state: &ReplaceCharPending, key: KeyEvent) -> HandlerResult {
        argument_char(key.code).map_or(HandlerResult::Cancel, |c| {
            HandlerResult::Execute(NormalCommand::Replace(c))
        })
    }
}
