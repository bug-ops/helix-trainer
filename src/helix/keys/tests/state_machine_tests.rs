//! Tests for `InputStateMachine`

use crate::testing::normal;
use std::assert_matches;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::nz;
use crate::grammar::commands::*;
use crate::helix::keys::{
    HandlerResult, InputState, InputStateMachine, RegisterPreview, handlers::count::MAX_COUNT,
};
use crate::helix::register::Register;

#[test]
fn test_state_machine_initial_state() {
    let sm = InputStateMachine::new();
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_goto_sequence() {
    let mut sm = InputStateMachine::new();

    // Press 'g' - transition to GotoPending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(sm.state(), InputState::GotoPending);

    // Press 'g' again - execute "gg"
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Execute(_));
    assert_eq!(result.command(), Some(&normal(CMD_GOTO_FILE_START)));
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_find_sequence() {
    let mut sm = InputStateMachine::new();

    // Press 'f' - transition to FindCharPending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(sm.state(), InputState::FindCharPending { .. });

    // Press 'a' - execute "fa"
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Execute(_));
    assert_eq!(result.command(), Some(&normal("fa")));
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_count_sequence() {
    let mut sm = InputStateMachine::new();

    // Press '1' - transition to CountPending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(sm.state(), InputState::CountPending { .. });
    assert_eq!(sm.pending_count(), Some(1));

    // Press '2' - continue building count
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_eq!(sm.pending_count(), Some(12));

    // Press 'j' - execute "12j"
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Execute(_));
    assert_eq!(result.command(), Some(&normal("12j")));
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_cancel_returns_to_base() {
    let mut sm = InputStateMachine::new();

    // Press 'g' - transition to GotoPending
    sm.process_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
    assert_matches!(sm.state(), InputState::GotoPending);

    // Press Escape - cancel
    let result = sm.process_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Cancel);
    assert!(sm.state().is_base());
}

/// #716: Helix drops the count at a register prefix, so `3"ay` is `"ay`
#[test]
fn test_state_machine_count_then_register_drops_the_count() {
    let mut sm = InputStateMachine::new();

    let [.., result] = ['3', '"', 'a', 'y']
        .map(|c| sm.process_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)));

    assert_eq!(
        result,
        HandlerResult::Execute(crate::testing::normal("\"ay"))
    );
    assert!(sm.state().is_base());
}

fn press(sm: &mut InputStateMachine, keys: &str) -> HandlerResult {
    keys.chars()
        .map(|c| sm.process_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)))
        .last()
        .expect("non-empty key sequence")
}

/// #770: a count typed after the register name reaches the register command
#[test]
fn test_state_machine_register_then_count_reaches_the_command() {
    let mut sm = InputStateMachine::new();
    for (keys, command) in [("\"a2c", "\"ac"), ("\"a12c", "\"ac"), ("\"a10c", "\"ac")] {
        let count = keys[2..keys.len() - 1].parse().unwrap();
        assert_eq!(
            press(&mut sm, keys),
            HandlerResult::Execute(normal(command).with_count(nz(count))),
            "{keys}"
        );
        assert!(sm.state().is_base(), "{keys}");
    }
    for op in ['p', 'P', 'R', 'y', 'd'] {
        assert_eq!(
            press(&mut sm, &format!("\"a3{op}")),
            HandlerResult::Execute(normal(&format!("\"a{op}")).with_count(nz(3))),
            "{op}"
        );
        assert!(sm.state().is_base(), "{op}");
    }
}

/// #770: hx drops a count typed before the register
#[test]
fn test_state_machine_count_before_register_does_not_reach_change() {
    let mut sm = InputStateMachine::new();
    assert_eq!(
        press(&mut sm, "2\"ac"),
        HandlerResult::Execute(normal("\"ac"))
    );
    assert_eq!(
        press(&mut sm, "2\"a3c"),
        HandlerResult::Execute(normal("\"ac").with_count(nz(3)))
    );
}

#[test]
fn test_state_machine_register_count_is_clamped() {
    let mut sm = InputStateMachine::new();
    assert_eq!(
        press(&mut sm, "\"a99999c"),
        HandlerResult::Execute(normal("\"ac").with_count(nz(MAX_COUNT)))
    );
}

#[test]
fn test_state_machine_counted_register_still_cancels_other_keys() {
    let mut sm = InputStateMachine::new();
    for keys in ["\"a0", "\"a2x", "\"a2\u{1b}"] {
        assert_eq!(press(&mut sm, keys), HandlerResult::Cancel, "{keys:?}");
        assert!(sm.state().is_base(), "{keys:?}");
    }
}

#[test]
fn test_state_machine_counted_register_passes_the_count_to_a_chord() {
    let mut sm = InputStateMachine::new();
    press(&mut sm, "\"a2");
    assert_eq!(
        sm.process_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL)),
        HandlerResult::Execute(normal("Ctrl-d").with_count(nz(2)))
    );
}

#[test]
fn test_state_machine_reset() {
    let mut sm = InputStateMachine::new();

    sm.process_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
    assert_matches!(sm.state(), InputState::GotoPending);

    sm.reset();
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_surround_add_sequence() {
    let mut sm = InputStateMachine::new();

    // Press 'm' - transition to MatchPending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(sm.state(), InputState::MatchPending { .. });

    // Press 's' - transition to SurroundAddPending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(sm.state(), InputState::SurroundAddPending);

    // Press '(' - execute "ms("
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('('), KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Execute(_));
    assert_eq!(result.command(), Some(&normal("ms(")));
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_surround_delete_sequence() {
    let mut sm = InputStateMachine::new();

    // Press 'm' - transition to MatchPending
    sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert_matches!(sm.state(), InputState::MatchPending { .. });

    // Press 'd' - transition to SurroundDeletePending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(sm.state(), InputState::SurroundDeletePending { .. });

    // Press '{' - execute "md{"
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('{'), KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Execute(_));
    assert_eq!(result.command(), Some(&normal("md{")));
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_surround_replace_sequence() {
    let mut sm = InputStateMachine::new();

    // Press 'm' - transition to MatchPending
    sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert_matches!(sm.state(), InputState::MatchPending { .. });

    // Press 'r' - transition to SurroundReplaceFromPending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(sm.state(), InputState::SurroundReplaceFromPending { .. });

    // Press '(' - transition to SurroundReplaceToPending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('('), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(
        sm.state(),
        InputState::SurroundReplaceToPending {
            from_char: '(',
            count: None
        }
    );

    // Press '[' - execute "mr(["
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Execute(_));
    assert_eq!(result.command(), Some(&normal("mr([")));
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_surround_escape_cancels() {
    let mut sm = InputStateMachine::new();

    // Go to SurroundAddPending
    sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    sm.process_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
    assert_matches!(sm.state(), InputState::SurroundAddPending);

    // Press Escape - should cancel
    let result = sm.process_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Cancel);
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_text_object_around_sequence() {
    let mut sm = InputStateMachine::new();

    // Press 'm' - transition to MatchPending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(sm.state(), InputState::MatchPending { .. });

    // Press 'a' - transition to TextObjectAroundPending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(sm.state(), InputState::TextObjectAroundPending { .. });

    // Press 'w' - execute "maw"
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Execute(_));
    assert_eq!(result.command(), Some(&normal("maw")));
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_text_object_inside_sequence() {
    let mut sm = InputStateMachine::new();

    // Press 'm' - transition to MatchPending
    sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert_matches!(sm.state(), InputState::MatchPending { .. });

    // Press 'i' - transition to TextObjectInsidePending
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE));
    assert!(result.is_transition());
    assert_matches!(sm.state(), InputState::TextObjectInsidePending { .. });

    // Press '(' - execute "mi("
    let result = sm.process_key(KeyEvent::new(KeyCode::Char('('), KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Execute(_));
    assert_eq!(result.command(), Some(&normal("mi(")));
    assert!(sm.state().is_base());
}

#[test]
fn test_state_machine_text_object_escape_cancels() {
    let mut sm = InputStateMachine::new();

    // Go to TextObjectAroundPending
    sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    sm.process_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    assert_matches!(sm.state(), InputState::TextObjectAroundPending { .. });

    // Press Escape - should cancel
    let result = sm.process_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_matches!(result, HandlerResult::Cancel);
    assert!(sm.state().is_base());
}

// ==================== Surround preview accessor tests ====================

#[test]
fn test_pending_surround_preview_none_in_base() {
    let sm = InputStateMachine::new();
    // In BaseState, pending_surround_preview should return None
    assert!(sm.pending_surround_preview().is_none());
}

#[test]
fn test_pending_surround_preview_none_in_match_pending() {
    let mut sm = InputStateMachine::new();
    // Transition to MatchPending
    sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert_matches!(sm.state(), InputState::MatchPending { .. });
    // Still no preview in MatchPending
    assert!(sm.pending_surround_preview().is_none());
}

#[test]
fn test_pending_surround_preview_none_in_surround_replace_from() {
    let mut sm = InputStateMachine::new();
    // Go to SurroundReplaceFromPending
    sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    sm.process_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
    assert_matches!(sm.state(), InputState::SurroundReplaceFromPending { .. });
    // Still no preview - we don't know which bracket yet
    assert!(sm.pending_surround_preview().is_none());
}

#[test]
fn test_pending_surround_preview_replace() {
    use crate::helix::keys::SurroundPreview;

    let mut sm = InputStateMachine::new();
    // Go to SurroundReplaceToPending with from_char='('
    sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    sm.process_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
    sm.process_key(KeyEvent::new(KeyCode::Char('('), KeyModifiers::NONE));

    assert_matches!(
        sm.state(),
        InputState::SurroundReplaceToPending {
            from_char: '(',
            count: None
        }
    );

    // Should return Replace variant with the from_char
    let preview = sm.pending_surround_preview();
    assert!(preview.is_some());
    assert_eq!(preview.unwrap(), SurroundPreview::Replace('('));
}

#[test]
fn test_pending_surround_replace_char() {
    let mut sm = InputStateMachine::new();
    // In BaseState, pending_surround_replace_char should return None
    assert!(sm.pending_surround_replace_char().is_none());

    // Go to SurroundReplaceToPending
    sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    sm.process_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
    sm.process_key(KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE));

    // Now should return the from_char
    assert_eq!(sm.pending_surround_replace_char(), Some('['));
}

#[test]
fn test_pending_surround_replace_char_various_brackets() {
    let brackets = ['(', '[', '{', '<', '"', '\''];

    for bracket in brackets {
        let mut sm = InputStateMachine::new();
        sm.process_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        sm.process_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
        sm.process_key(KeyEvent::new(KeyCode::Char(bracket), KeyModifiers::NONE));

        assert_eq!(
            sm.pending_surround_replace_char(),
            Some(bracket),
            "Expected pending_surround_replace_char to return Some('{}') but got {:?}",
            bracket,
            sm.pending_surround_replace_char()
        );
    }
}

fn events(keys: &[&str]) -> Vec<crossterm::event::KeyEvent> {
    keys.iter()
        .map(|key| crate::helix::keys::parse_helix_key_string(key).unwrap())
        .collect()
}

#[test]
fn test_apply_canonical_expansion_multi_token_commits_and_resolves() {
    let mut sm = InputStateMachine::new();
    let resolved = sm.apply_canonical_expansion(&events(&["g", "e"]));
    assert_eq!(resolved, Some(normal(CMD_GOTO_LAST_LINE)));
    assert!(sm.state().is_base());
}

#[test]
fn test_apply_canonical_expansion_single_token_landing_on_a_prefix_is_discarded() {
    // A single-token target that itself lands on a further-pending state
    // (e.g. remapping a key to `find_next_char`) is never actually routed
    // through this method in production - callers bypass it entirely for
    // single-token expansions (see S6 rule 3) and dispatch that one token
    // directly instead, which *does* leave the machine pending exactly
    // like un-remapped "f" -> FindCharPending. This method's own contract
    // requires the final token to execute, so given this input it
    // correctly discards rather than committing a half-resolved state.
    let mut sm = InputStateMachine::new();
    let resolved = sm.apply_canonical_expansion(&events(&["f"]));
    assert_eq!(resolved, None);
    assert!(
        sm.state().is_base(),
        "a discarded expansion must not mutate state"
    );
}

#[test]
fn test_apply_canonical_expansion_discards_on_cancel() {
    let mut sm = InputStateMachine::new();
    // "gx" is not a valid goto second key - GotoPending cancels on it.
    let resolved = sm.apply_canonical_expansion(&events(&["g", "x"]));
    assert_eq!(resolved, None);
    assert!(
        sm.state().is_base(),
        "a discarded expansion must not mutate state"
    );
}

/// Feeds `keys` (Helix key strings) and returns the final command, if any.
fn run_keys(keys: &[&str]) -> Option<String> {
    let mut sm = InputStateMachine::new();
    keys.iter().fold(None, |_, key| {
        match sm.process_key(crate::helix::keys::parse_helix_key_string(key).unwrap()) {
            crate::helix::keys::HandlerResult::Execute(cmd) => Some(cmd.to_string()),
            _ => None,
        }
    })
}

#[test]
fn test_keep_and_remove_prompts_assemble_pattern_commands() {
    assert_eq!(run_keys(&["K", "a", "Enter"]).as_deref(), Some("K a"));
    assert_eq!(
        run_keys(&["Alt-K", "a", "?", "Enter"]).as_deref(),
        Some("Alt-K a?")
    );
    assert_eq!(
        run_keys(&["?", "s", "u", "m", "Enter"]).as_deref(),
        Some("? sum")
    );
}

#[test]
fn test_prompts_cancel_on_escape_without_executing() {
    for opener in ["K", "Alt-K", "?"] {
        assert_eq!(run_keys(&[opener, "a", "Escape"]), None, "{opener}");
    }
}

#[test]
fn pending_register_follows_the_register_prefix() {
    let mut sm = InputStateMachine::new();
    let mut press = |key: char| {
        sm.process_key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE));
        sm.pending_register()
    };

    assert_eq!(press('g'), None);
    assert_eq!(press('g'), None);
    assert_eq!(press('"'), Some(RegisterPreview::SelectingRegister));
    assert_eq!(
        press('a'),
        Some(RegisterPreview::AwaitingOperator(Register::from('a')))
    );
    assert_eq!(press('y'), None);
}

#[test]
fn test_end_unmatched_replace_only_checks_a_pending_mr_from() {
    let mut machine = InputStateMachine::new();
    let mut checked = Vec::new();
    for c in ['2', 'm', 'r', '('] {
        machine.process_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        let result = machine.end_unmatched_replace(|from, count| {
            checked.push((from, count.get()));
            Ok(())
        });
        assert!(result.is_ok());
    }

    assert_eq!(checked, [('(', 2)]);
    assert!(!machine.state().is_base());
}
