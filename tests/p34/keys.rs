//! Key-sequence driver for the P3-P4 batch: `<Esc>`, `<Enter>` and `<Tab>` name those keys.

use crate::common::{content, key, play, scenario};
use crossterm::event::{KeyCode, KeyModifiers};
use helix_trainer::helix::Language;
use helix_trainer::ui::AppState;

/// A task whose target is never reached, so every key is applied.
pub(crate) fn editor(setup: &str, language: Option<Language>) -> AppState {
    let mut task = scenario("accept_p34", setup, (0, 0), "unreachable target", (0, 0));
    task.setup.language = language;
    play(task)
}

pub(crate) fn press(state: &mut AppState, keys: &str) {
    let mut rest = keys;
    while let Some(ch) = rest.chars().next() {
        let named = [
            ("<Esc>", KeyCode::Esc),
            ("<Enter>", KeyCode::Enter),
            ("<Tab>", KeyCode::Tab),
        ]
        .into_iter()
        .find(|(name, _)| rest.starts_with(name));
        let (code, len) = match named {
            Some((name, code)) => (code, name.len()),
            None => (KeyCode::Char(ch), ch.len_utf8()),
        };
        let modifiers = match code {
            KeyCode::Char(c) if c.is_uppercase() => KeyModifiers::SHIFT,
            _ => KeyModifiers::NONE,
        };
        key(state, code, modifiers);
        rest = &rest[len..];
    }
}

#[track_caller]
pub(crate) fn assert_keys(setup: &str, keys: &str, expected: &str) {
    let mut state = editor(setup, None);
    press(&mut state, keys);
    assert_eq!(content(&state), expected, "keys {keys:?} on {setup:?}");
}

#[track_caller]
pub(crate) fn assert_rust_keys(setup: &str, keys: &str, expected: &str) {
    let mut state = editor(setup, Some(Language::Rs));
    press(&mut state, keys);
    assert_eq!(content(&state), expected, "keys {keys:?} on {setup:?}");
}
