//! Tests for `TextObject` handlers

use std::assert_matches;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::helix::normal_command::NormalCommand;
use crate::input::typestate::{
    HandlerResult, InputHandler, KeyHandler, TextObjectAroundPending, TextObjectInsidePending,
};

// ============================================================================
// TextObjectAroundPending tests
// ============================================================================

#[test]
fn test_text_object_around_word() {
    let result = KeyHandler::handle_key(
        &TextObjectAroundPending { count: None },
        KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "maw");
}

#[test]
fn test_text_object_around_word_big() {
    let result = KeyHandler::handle_key(
        &TextObjectAroundPending { count: None },
        KeyEvent::new(KeyCode::Char('W'), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "maW");
}

#[test]
fn test_text_object_around_parens() {
    let result = KeyHandler::handle_key(
        &TextObjectAroundPending { count: None },
        KeyEvent::new(KeyCode::Char('('), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "ma(");
}

#[test]
fn test_text_object_around_quotes() {
    let result = KeyHandler::handle_key(
        &TextObjectAroundPending { count: None },
        KeyEvent::new(KeyCode::Char('"'), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "ma\"");
}

#[test]
fn test_text_object_around_paragraph() {
    let result = KeyHandler::handle_key(
        &TextObjectAroundPending { count: None },
        KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "map");
}

#[test]
fn test_text_object_around_escape_cancels() {
    let result = KeyHandler::handle_key(
        &TextObjectAroundPending { count: None },
        KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Cancel);
}

#[test]
fn test_text_object_around_invalid_cancels() {
    let result = KeyHandler::handle_key(
        &TextObjectAroundPending { count: None },
        KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Cancel);
}

// ============================================================================
// TextObjectInsidePending tests
// ============================================================================

#[test]
fn test_text_object_inside_word() {
    let result = KeyHandler::handle_key(
        &TextObjectInsidePending { count: None },
        KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "miw");
}

#[test]
fn test_text_object_inside_brackets() {
    let result = KeyHandler::handle_key(
        &TextObjectInsidePending { count: None },
        KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "mi[");
}

#[test]
fn test_text_object_inside_braces() {
    let result = KeyHandler::handle_key(
        &TextObjectInsidePending { count: None },
        KeyEvent::new(KeyCode::Char('{'), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "mi{");
}

#[test]
fn test_text_object_inside_angle_brackets() {
    let result = KeyHandler::handle_key(
        &TextObjectInsidePending { count: None },
        KeyEvent::new(KeyCode::Char('<'), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "mi<");
}

#[test]
fn test_text_object_inside_single_quote() {
    let result = KeyHandler::handle_key(
        &TextObjectInsidePending { count: None },
        KeyEvent::new(KeyCode::Char('\''), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "mi'");
}

#[test]
fn test_text_object_inside_backtick() {
    let result = KeyHandler::handle_key(
        &TextObjectInsidePending { count: None },
        KeyEvent::new(KeyCode::Char('`'), KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Execute(cmd) if cmd.to_string() == "mi`");
}

#[test]
fn test_text_object_inside_escape_cancels() {
    let result = KeyHandler::handle_key(
        &TextObjectInsidePending { count: None },
        KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
    );
    assert_matches!(result, HandlerResult::Cancel);
}

/// FR-084: any character but a letter or digit without an object names a pair.
#[test]
fn any_other_character_names_a_pair_object() {
    for object in ['|', '_', '*', ' ', '5', 'z', 'é', '«'] {
        let result = <KeyHandler as InputHandler<TextObjectInsidePending>>::handle_key(
            &TextObjectInsidePending { count: None },
            KeyEvent::new(KeyCode::Char(object), KeyModifiers::NONE),
        );
        if object.is_ascii_alphanumeric() {
            assert_matches!(result, HandlerResult::Cancel, "{object:?}");
        } else {
            assert_matches!(
                result,
                HandlerResult::Execute(NormalCommand::TextObject { object: named, .. })
                    if named == object,
                "{object:?}"
            );
        }
    }
}
