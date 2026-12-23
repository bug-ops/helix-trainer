//! Holdout for the P3-P4 batch, keyboard input, prompts and rendering.

#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;
#[path = "p34/keys.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod keys;

use common::screen_text;
use keys::{assert_keys, editor, press};

#[test]
fn test_668_invalid_search_regex_is_reported() {
    let mut state = editor("abc\n", None);

    press(&mut state, "/(<Enter>");

    assert!(
        state
            .ui
            .notifications
            .visible()
            .any(|n| n.message().to_lowercase().contains("regex")),
        "no message about the regex"
    );
}

#[test]
fn test_778_composed_character_stays_literal() {
    assert_keys("ab\u{c7}x\n", "f\u{c7}d", "x\n");
}

#[test]
fn test_778_search_prompt_takes_non_ascii_text() {
    assert_keys("ab \u{e9}\n", "/\u{e9}<Enter>d", "ab \n");
}

#[test]
fn test_781_combining_mark_is_drawn_under_the_cursor() {
    let state = editor("e\u{301}x\n", None);

    assert!(screen_text(&state).contains("e\u{301}x"));
}
