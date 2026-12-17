//! #719: every recorded key is visible in the key history popup.

use crate::common::{delete_scenario, key, play, screen_text, type_keys};
use crossterm::event::{KeyCode, KeyModifiers};

fn assert_visible(code: KeyCode, symbol: char) {
    let mut state = play(delete_scenario("accept_history"));
    type_keys(&mut state, "i");

    key(&mut state, code, KeyModifiers::NONE);

    assert!(
        screen_text(&state).contains(symbol),
        "{symbol:?} is not drawn"
    );
}

#[test]
fn test_719_enter_is_drawn() {
    assert_visible(KeyCode::Enter, '↵');
}

#[test]
fn test_719_backspace_is_drawn() {
    assert_visible(KeyCode::Backspace, '⌫');
}

#[test]
fn test_719_left_arrow_is_drawn() {
    assert_visible(KeyCode::Left, '←');
}
