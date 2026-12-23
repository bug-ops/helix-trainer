//! The key events that type a command or an Insert-mode input
//!
//! What a macro records: an action is stored as the keys that type it, so replay is typing.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::helix::keys::key_mapping::tokenize;
use crate::helix::keys::parse_helix_key_string;

/// The key that types `ch` as text or as a command's argument.
pub(super) fn char_key(ch: char) -> KeyEvent {
    let code = match ch {
        '\n' => KeyCode::Enter,
        '\t' => KeyCode::Tab,
        other => KeyCode::Char(other),
    };
    KeyEvent::new(code, KeyModifiers::NONE)
}

/// The keys of a command's key text: `gg`, `Alt-;`, `Ctrl-w`, `Left`.
pub(super) fn command_keys(text: &str) -> impl Iterator<Item = KeyEvent> {
    tokenize(text).into_iter().filter_map(|token| {
        let mut chars = token.chars();
        match (chars.next(), chars.next()) {
            (Some(ch), None) => Some(char_key(ch)),
            _ => parse_helix_key_string(token).map(|mut key| {
                if matches!(key.code, KeyCode::Char(_)) {
                    key.modifiers.remove(KeyModifiers::SHIFT);
                }
                key
            }),
        }
    })
}
