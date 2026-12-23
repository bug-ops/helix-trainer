//! `FindCharPending` handler - handles input after 'f'/'F'/'t'/'T'
//!
//! Waits for a character to search for and produces the full command.

use crossterm::event::KeyEvent;

use super::{InputHandler, KeyHandler, argument_char};
use crate::helix::keys::{
    handler_result::HandlerResult,
    state_types::{CountedFindCharPending, FindCharPending},
};
use crate::helix::normal_command::NormalCommand;

impl InputHandler<FindCharPending> for KeyHandler {
    fn handle_key(state: &FindCharPending, key: KeyEvent) -> HandlerResult {
        argument_char(key.code).map_or(HandlerResult::Cancel, |ch| {
            HandlerResult::Execute(NormalCommand::Find {
                motion: state.motion,
                ch,
                count: None,
            })
        })
    }
}

impl InputHandler<CountedFindCharPending> for KeyHandler {
    fn handle_key(state: &CountedFindCharPending, key: KeyEvent) -> HandlerResult {
        argument_char(key.code).map_or(HandlerResult::Cancel, |ch| {
            HandlerResult::Execute(NormalCommand::Find {
                motion: state.motion,
                ch,
                count: Some(state.count),
            })
        })
    }
}
