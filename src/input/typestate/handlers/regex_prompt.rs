//! `RegexPromptPending` handler
//!
//! Accumulates the pattern buffer for the `s`/`S`/`K`/`Alt-K` regex-selection
//! prompts and the `/`/`?` search prompts.
//! Cloned from `handlers/command_line.rs`: the simulator never enters a
//! dedicated "regex prompt mode" — this handler only collects text; the
//! assembled `"<command id> <pattern>"` string (e.g. `"s foo"`, `"? sum"`,
//! `"Alt-K a"`) is executed atomically once, on Enter.
//!
//! Enter forwards the pattern as typed, valid or not: compiling it is the
//! simulator's job, and its `InvalidRegex` reaches the user as a visible error
//! (FR-131).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{InputHandler, KeyHandler};
use crate::helix::normal_command::NormalCommand;
use crate::input::typestate::{
    handler_result::HandlerResult, input_state::InputState, state_types::RegexPromptPending,
};
use crate::limits::MAX_COMMAND_LINE_LEN;

impl InputHandler<RegexPromptPending> for KeyHandler {
    fn handle_key(state: &RegexPromptPending, key: KeyEvent) -> HandlerResult {
        match key.code {
            KeyCode::Esc => HandlerResult::Cancel,

            KeyCode::Backspace => {
                if state.buffer.is_empty() {
                    HandlerResult::Cancel
                } else {
                    let mut buffer = state.buffer.clone();
                    buffer.pop();
                    HandlerResult::Transition(InputState::RegexPromptPending {
                        kind: state.kind,
                        buffer,
                    })
                }
            }

            KeyCode::Enter => {
                if state.buffer.is_empty() {
                    HandlerResult::Cancel
                } else {
                    HandlerResult::Execute(NormalCommand::Prompt {
                        kind: state.kind,
                        pattern: state.buffer.clone(),
                    })
                }
            }

            KeyCode::Char(c)
                if !c.is_control()
                    && !key.modifiers.contains(KeyModifiers::ALT)
                    && !key.modifiers.contains(KeyModifiers::CONTROL)
                    && state.buffer.len() + c.len_utf8() <= MAX_COMMAND_LINE_LEN =>
            {
                let mut buffer = state.buffer.clone();
                buffer.push(c);
                HandlerResult::Transition(InputState::RegexPromptPending {
                    kind: state.kind,
                    buffer,
                })
            }

            // Unrecognised key (arrows, F-keys, control or over-length chars, or a
            // modifier-carrying char): never cancel on this, just ignore it.
            _ => HandlerResult::Stay,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helix::normal_command::PromptKind;
    use crate::testing::normal;

    fn state(kind: PromptKind, buffer: &str) -> RegexPromptPending {
        RegexPromptPending {
            kind,
            buffer: buffer.to_string(),
        }
    }

    fn char_key(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn appends_printable_chars() {
        let result = KeyHandler::handle_key(&state(PromptKind::SelectRegex, "fo"), char_key('o'));
        assert_eq!(
            result,
            HandlerResult::Transition(InputState::RegexPromptPending {
                kind: PromptKind::SelectRegex,
                buffer: "foo".to_string()
            })
        );
    }

    #[test]
    fn backspace_pops_last_char() {
        let result = KeyHandler::handle_key(
            &state(PromptKind::SelectRegex, "foo"),
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
        );
        assert_eq!(
            result,
            HandlerResult::Transition(InputState::RegexPromptPending {
                kind: PromptKind::SelectRegex,
                buffer: "fo".to_string()
            })
        );
    }

    #[test]
    fn backspace_on_empty_buffer_cancels() {
        let result = KeyHandler::handle_key(
            &state(PromptKind::SelectRegex, ""),
            KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
        );
        assert_eq!(result, HandlerResult::Cancel);
    }

    #[test]
    fn enter_on_empty_buffer_cancels() {
        let result = KeyHandler::handle_key(
            &state(PromptKind::SelectRegex, ""),
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert_eq!(result, HandlerResult::Cancel);
    }

    #[test]
    fn enter_on_valid_pattern_executes_with_select_regex_prefix() {
        let result = KeyHandler::handle_key(
            &state(PromptKind::SelectRegex, "foo"),
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert_eq!(result, HandlerResult::Execute(normal("s foo")));
    }

    #[test]
    fn enter_on_valid_pattern_executes_with_split_selection_prefix() {
        let result = KeyHandler::handle_key(
            &state(PromptKind::SplitSelection, ","),
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert_eq!(result, HandlerResult::Execute(normal("S ,")));
    }

    #[test]
    fn enter_on_valid_pattern_executes_search_with_slash_prefix() {
        let result = KeyHandler::handle_key(
            &state(PromptKind::Search, "sum"),
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        );
        assert_eq!(result, HandlerResult::Execute(normal("/ sum")));
    }

    fn enter() -> KeyEvent {
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
    }

    #[test]
    fn enter_assembles_the_command_id_for_every_new_kind() {
        for (kind, expected) in [
            (PromptKind::SearchBackward, "? sum"),
            (PromptKind::KeepSelections, "K sum"),
            (PromptKind::RemoveSelections, "Alt-K sum"),
        ] {
            assert_eq!(
                KeyHandler::handle_key(&state(kind, "sum"), enter()),
                HandlerResult::Execute(normal(expected))
            );
        }
    }

    #[test]
    fn every_prompt_forwards_an_invalid_regex_so_the_simulator_reports_it() {
        for (kind, expected) in [
            (PromptKind::SelectRegex, "s a("),
            (PromptKind::SplitSelection, "S a("),
            (PromptKind::Search, "/ a("),
            (PromptKind::SearchBackward, "? a("),
            (PromptKind::KeepSelections, "K a("),
            (PromptKind::RemoveSelections, "Alt-K a("),
        ] {
            assert_eq!(
                KeyHandler::handle_key(&state(kind, "a("), enter()),
                HandlerResult::Execute(normal(expected))
            );
        }
    }

    #[test]
    fn question_mark_is_buffered_as_text_in_every_prompt() {
        for kind in [
            PromptKind::SelectRegex,
            PromptKind::SplitSelection,
            PromptKind::Search,
            PromptKind::SearchBackward,
            PromptKind::KeepSelections,
            PromptKind::RemoveSelections,
        ] {
            assert_eq!(
                KeyHandler::handle_key(&state(kind, "a"), char_key('?')),
                HandlerResult::Transition(InputState::RegexPromptPending {
                    kind,
                    buffer: "a?".to_string()
                })
            );
        }
    }

    #[test]
    fn search_prompt_typed_chars_are_buffered_not_executed() {
        let result = KeyHandler::handle_key(&state(PromptKind::Search, "su"), char_key('d'));
        assert_eq!(
            result,
            HandlerResult::Transition(InputState::RegexPromptPending {
                kind: PromptKind::Search,
                buffer: "sud".to_string()
            })
        );
    }

    #[test]
    fn search_prompt_empty_enter_and_escape_cancel() {
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(
            KeyHandler::handle_key(&state(PromptKind::Search, ""), enter),
            HandlerResult::Cancel
        );
        assert_eq!(
            KeyHandler::handle_key(
                &state(PromptKind::Search, "sum"),
                KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
            ),
            HandlerResult::Cancel
        );
    }

    #[test]
    fn search_prompt_buffer_length_is_capped() {
        let full = "x".repeat(MAX_COMMAND_LINE_LEN);
        let result = KeyHandler::handle_key(&state(PromptKind::Search, &full), char_key('y'));
        assert_eq!(result, HandlerResult::Stay);
    }

    #[test]
    fn escape_cancels() {
        let result = KeyHandler::handle_key(
            &state(PromptKind::SelectRegex, "foo"),
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );
        assert_eq!(result, HandlerResult::Cancel);
    }

    #[test]
    fn alt_and_ctrl_chars_are_ignored_not_cancelled() {
        let alt_key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::ALT);
        assert_eq!(
            KeyHandler::handle_key(&state(PromptKind::SelectRegex, "fo"), alt_key),
            HandlerResult::Stay
        );

        let ctrl_key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(
            KeyHandler::handle_key(&state(PromptKind::SelectRegex, "fo"), ctrl_key),
            HandlerResult::Stay
        );
    }

    #[test]
    fn non_ascii_char_is_appended() {
        let result = KeyHandler::handle_key(&state(PromptKind::SelectRegex, "fo"), char_key('é'));
        assert_eq!(
            result,
            HandlerResult::Transition(InputState::RegexPromptPending {
                kind: PromptKind::SelectRegex,
                buffer: "foé".to_string()
            })
        );
    }

    /// The limit counts bytes: a two-byte character does not fit in the last free byte.
    #[test]
    fn multi_byte_char_never_exceeds_the_length_cap() {
        let almost_full = "x".repeat(MAX_COMMAND_LINE_LEN - 1);
        let result =
            KeyHandler::handle_key(&state(PromptKind::SelectRegex, &almost_full), char_key('é'));
        assert_eq!(result, HandlerResult::Stay);
    }

    #[test]
    fn arrow_key_is_ignored_not_cancelled() {
        let result = KeyHandler::handle_key(
            &state(PromptKind::SelectRegex, "fo"),
            KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        );
        assert_eq!(result, HandlerResult::Stay);
    }

    #[test]
    fn buffer_length_is_capped() {
        let full = "x".repeat(MAX_COMMAND_LINE_LEN);
        let result = KeyHandler::handle_key(&state(PromptKind::SelectRegex, &full), char_key('y'));
        assert_eq!(result, HandlerResult::Stay);
    }
}
