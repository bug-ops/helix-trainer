//! Integration tests for UI state with multi-key command handling
//!
//! These tests verify that the UI layer correctly handles multi-key commands
//! like 'dd', 'gg', 'r<char>' through the typestate-based `InputStateMachine`.

use helix_trainer::config::{
    CursorSpec, Pos, Scenario, ScenarioMetadata, ScoringConfig, Setup, Solution, TargetState,
};
use helix_trainer::error::UserError;
use helix_trainer::gamification::{ProfileStorage, UserProfile};
use helix_trainer::input::keymap::CanonicalKeys;
use helix_trainer::input::typestate::InputState;
use helix_trainer::learning::PerformanceTracker;
use helix_trainer::ui::state::{InputStateAccess, MenuData, TypedScreen};
use helix_trainer::ui::{AppState, Message};
use std::assert_matches;
use std::borrow::Cow;

/// Run `update` and execute the effects it requests, as the event loop does
fn update(state: &mut AppState, msg: Message) -> Result<(), helix_trainer::error::UserError> {
    let mut effects = Vec::new();
    let result = helix_trainer::ui::update(state, msg, &mut effects);
    for effect in effects {
        drop(effect.execute(&mut state.progress));
    }
    result
}

/// Build an `ExecuteCommand` message for a single physical key with no
/// keymap remap active - `keys` and `typed` are identical, matching every
/// keystroke these integration tests simulate.
fn exec(key: &'static str) -> Message {
    Message::ExecuteCommand {
        keys: CanonicalKeys::parse(key).unwrap().into(),
        typed: Cow::Borrowed(key),
    }
}

/// Start the scenario at `index` the way the UI does: select it in the scenario list.
fn start_scenario_from_menu(state: &mut AppState, index: usize) -> Result<(), UserError> {
    state.screen = TypedScreen::Menu(MenuData {
        selected_item: index,
        ..MenuData::default()
    });
    update(state, Message::MenuSelect)
}

/// Helper to create `AppState` for testing
fn create_test_app_state(scenarios: Vec<Scenario>) -> AppState {
    let profile = UserProfile::new();
    let storage = ProfileStorage::with_path(
        tempfile::tempdir()
            .expect("create temp dir")
            .keep()
            .join("profile.json"),
    );
    let tracker = PerformanceTracker::new();
    AppState::new(scenarios, profile, storage, tracker)
}

/// Helper to create a simple test scenario
fn create_test_scenario(
    id: &str,
    setup_content: &str,
    setup_cursor: Pos,
    target_content: &str,
    target_cursor: Pos,
) -> Scenario {
    Scenario {
        id: helix_trainer::ids::ScenarioId::parse(id).expect("valid scenario id fixture"),
        name: "Test Scenario".to_string(),
        description: "Test scenario for integration testing".to_string(),
        setup: Setup {
            file_content: setup_content.to_string(),
            language: None,
            cursor: CursorSpec::Point(setup_cursor),
        },
        target: TargetState {
            file_content: target_content.to_string(),
            cursor: CursorSpec::Point(target_cursor),
        },
        solution: Solution {
            commands: vec!["test".to_string()],
            description: "Test solution".to_string(),
        },
        hints: vec![],
        scoring: ScoringConfig {
            optimal_count: std::num::NonZeroUsize::new(1).unwrap(),
            max_points: 100,
            tolerance: 0,
        },
        metadata: ScenarioMetadata::default(),
    }
}

#[test]
fn test_replace_command_multi_key() {
    // Test scenario: replace 'x' with 'e' in "Hxllo"
    let scenario = create_test_scenario(
        "test_replace",
        "Hxllo",
        Pos::new(0, 1), // cursor on 'x'
        "Hello",
        Pos::new(0, 1),
    );

    let mut state = create_test_app_state(vec![scenario]);

    // Start the scenario
    start_scenario_from_menu(&mut state, 0).unwrap();

    // First key: 'r' - should transition to ReplaceCharPending state
    update(&mut state, exec("r")).unwrap();

    // Check that input state is ReplaceCharPending and command hasn't executed yet
    if let TypedScreen::Task(task_data) = &state.screen {
        assert_matches!(
            task_data.input_state().state(),
            InputState::ReplaceCharPending,
            "Expected ReplaceCharPending state after 'r', got {:?}",
            task_data.input_state().state()
        );
        // Content should still be "Hxllo" - nothing changed yet
        assert_eq!(task_data.session.playable().current_content(), "Hxllo");
    } else {
        panic!("Should be on Task screen");
    }

    // Second key: 'e' - should complete the 'r' command
    update(&mut state, exec("e")).unwrap();

    // After typestate refactoring and success popup changes:
    // - Session completes when target is reached
    // - We stay on Task screen with the session in its completed state
    // - After delay, CompleteScenario transitions to Results
    match &state.screen {
        TypedScreen::Task(task_data) => {
            // Input state should be back to Base after command execution
            assert!(
                task_data.input_state().state().is_base(),
                "Expected Base state after command, got {:?}",
                task_data.input_state().state()
            );
            // The editor state reads the same whether the task is active or completed
            assert_eq!(task_data.session.playable().current_content(), "Hello");
        }
        TypedScreen::Results(results_data) => {
            // Session completed and transitioned to Results
            assert!(results_data.feedback.success());
        }
        _ => panic!("Should be on Task or Results screen"),
    }
}

/// #556: an unparsable key token cannot be built into a message, so it never
/// reaches the pending `f` (which Space would have completed as `f<space>`)
#[test]
fn test_unparsable_key_token_is_dropped_and_keeps_the_pending_state() {
    let scenario = create_test_scenario(
        "test_unparsable",
        "a b",
        Pos::new(0, 0),
        "a b",
        Pos::new(0, 2),
    );
    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    update(&mut state, exec("f")).unwrap();
    assert!(CanonicalKeys::parse("Alt-nonsense").is_err());

    let TypedScreen::Task(task_data) = &state.screen else {
        panic!("Should be on Task screen");
    };
    assert_matches!(
        task_data.input_state().state(),
        InputState::FindCharPending { .. },
        "got {:?}",
        task_data.input_state().state()
    );
}

#[test]
fn test_xd_command_line_delete() {
    // Test scenario: delete line using Helix idiom 'xd' (select line + delete selection)
    // Target is different so xd won't auto-complete
    let scenario = create_test_scenario(
        "test_xd",
        "line1\nline2\nline3",
        Pos::new(1, 0),        // cursor on line2
        "line1\nline3\nextra", // Different target - won't auto-complete on xd
        Pos::new(1, 0),
    );

    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    // 'x' - selects current line (executes immediately)
    update(&mut state, exec("x")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        // Input state should be Base (single-key command executes immediately)
        assert!(task_data.input_state().state().is_base());
        // Content unchanged after x (selection only)
        assert_eq!(
            task_data.session.playable().current_content(),
            "line1\nline2\nline3"
        );
        // Selection should be set
        assert!(
            task_data.session.playable().current_selection().is_some(),
            "Selection should be set after 'x'"
        );
    } else {
        panic!("Should be on Task screen");
    }

    // 'd' - deletes the selection (executes immediately)
    update(&mut state, exec("d")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        // Input state should be Base
        assert!(task_data.input_state().state().is_base());
        assert_eq!(
            task_data.session.playable().current_content(),
            "line1\nline3"
        );
    } else {
        panic!("Should be on Task screen after xd (scenario incomplete)");
    }
}

#[test]
fn test_gg_command_multi_key() {
    // Test scenario: go to document start (target cursor different to avoid auto-complete)
    let scenario = create_test_scenario(
        "test_gg",
        "line1\nline2\nline3",
        Pos::new(2, 0), // cursor on line3
        "line1\nline2\nline3",
        Pos::new(0, 2), // cursor at different position - won't auto-complete on gg
    );

    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    // First 'g' - should transition to GotoPending state
    update(&mut state, exec("g")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        assert_matches!(
            task_data.input_state().state(),
            InputState::GotoPending,
            "Expected GotoPending state after 'g', got {:?}",
            task_data.input_state().state()
        );
    } else {
        panic!("Should be on Task screen");
    }

    // Second 'g' - executes 'gg' command but doesn't complete scenario
    update(&mut state, exec("g")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        // Input state should be back to Base
        assert!(task_data.input_state().state().is_base());
        let cursor = task_data.session.playable().current_cursor();
        assert_eq!(cursor, Pos::new(0, 0));
    } else {
        panic!("Should be on Task screen after gg (scenario incomplete)");
    }
}

#[test]
fn test_replace_command_valid_sequence() {
    // Test that 'rr' is valid - replace character with 'r'
    // Target is different to avoid auto-complete
    let scenario = create_test_scenario("test", "test", Pos::new(0, 0), "best", Pos::new(0, 0));

    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    // Press 'r' - should transition to ReplaceCharPending state
    update(&mut state, exec("r")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        assert_matches!(
            task_data.input_state().state(),
            InputState::ReplaceCharPending,
            "Expected ReplaceCharPending state after 'r', got {:?}",
            task_data.input_state().state()
        );
    } else {
        panic!("Should be on Task screen");
    }

    // Press 'r' again - this completes 'rr' (replace 't' with 'r')
    update(&mut state, exec("r")).unwrap();

    // Input state should be back to Base after command executes
    if let TypedScreen::Task(task_data) = &state.screen {
        assert!(task_data.input_state().state().is_base());
        // Content should be "rest" (replaced 't' with 'r')
        assert_eq!(task_data.session.playable().current_content(), "rest");
    } else {
        panic!("Should be on Task screen (scenario incomplete)");
    }
}

#[test]
fn test_single_key_command_immediate_execution() {
    // Test that single-key commands execute immediately
    // Target is different to avoid auto-complete
    let scenario = create_test_scenario(
        "test_single",
        "hello",
        Pos::new(0, 0),
        "hello",
        Pos::new(0, 2), // Different target position - won't auto-complete on 'l'
    );

    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    // Press 'l' (move right) - should execute immediately
    update(&mut state, exec("l")).unwrap();

    // Input state should be Base (single-key command executes immediately)
    if let TypedScreen::Task(task_data) = &state.screen {
        assert!(task_data.input_state().state().is_base());
        // Cursor should have moved
        assert_eq!(task_data.session.playable().current_cursor().col(), 1);
    } else {
        panic!("Should be on Task screen (scenario incomplete)");
    }
}

#[test]
fn test_replace_with_special_chars() {
    // Test replacing with various characters
    // Target is different to avoid auto-complete
    let scenario = create_test_scenario("test_special", "x", Pos::new(0, 0), "!!", Pos::new(0, 0));

    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    // Replace with '!'
    update(&mut state, exec("r")).unwrap();
    update(&mut state, exec("!")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        assert_eq!(task_data.session.playable().current_content(), "!");
    } else {
        panic!("Should be on Task screen (scenario incomplete)");
    }
}

#[test]
fn test_undo_integration() {
    // Test undo functionality (redo not yet implemented)
    // Target is different to avoid auto-complete
    let scenario = create_test_scenario(
        "test_undo",
        "line1\nline2",
        Pos::new(0, 0),
        "line1\nline2\nline3",
        Pos::new(0, 0),
    );

    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    // Delete line using Helix idiom: xd (select line + delete selection)
    update(&mut state, exec("x")).unwrap();
    update(&mut state, exec("d")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        assert_eq!(task_data.session.playable().current_content(), "line2");
    } else {
        panic!("Should be on Task screen (scenario incomplete)");
    }

    // Undo: u (undoes the delete, but note: undo is per-transaction so may need multiple u)
    update(&mut state, exec("u")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        // After undo, line1 should be restored
        assert_eq!(
            task_data.session.playable().current_content(),
            "line1\nline2"
        );
    } else {
        panic!("Should be on Task screen (scenario incomplete)");
    }

    // Note: Redo functionality (ctrl-r, U) is not yet implemented in HelixSimulator
    // The redo() method is currently a placeholder
}

#[test]
fn test_register_yank_paste_multi_key() {
    // "ay yanks into register a; a later plain 'y' overwrites only the
    // default register; "ap then proves register a survived independently.
    let scenario = create_test_scenario(
        "test_register",
        "alpha beta",
        Pos::new(0, 0),
        "aalpha beta",
        Pos::new(0, 1),
    );

    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    // '"' - transitions to RegisterPending
    update(&mut state, exec("\"")).unwrap();
    if let TypedScreen::Task(task_data) = &state.screen {
        assert_matches!(
            task_data.input_state().state(),
            helix_trainer::input::typestate::InputState::RegisterPending
        );
    } else {
        panic!("Should be on Task screen");
    }

    // 'a' - selects register a, transitions to RegisterOpPending
    update(&mut state, exec("a")).unwrap();
    if let TypedScreen::Task(task_data) = &state.screen {
        assert_matches!(
            task_data.input_state().state(),
            helix_trainer::input::typestate::InputState::RegisterOpPending { register, .. }
                if *register == helix_trainer::helix::Register::from('a')
        );
        // Nothing executed yet
        assert_eq!(task_data.session.playable().current_content(), "alpha beta");
    } else {
        panic!("Should be on Task screen");
    }

    // 'y' - completes "ay, yanking the char under cursor ('a') into register a
    update(&mut state, exec("y")).unwrap();
    if let TypedScreen::Task(task_data) = &state.screen {
        assert!(task_data.input_state().state().is_base());
        assert_eq!(task_data.session.playable().current_content(), "alpha beta");
    } else {
        panic!("Should be on Task screen (scenario incomplete)");
    }

    // Overwrite the default register - must not disturb register a
    update(&mut state, exec("y")).unwrap();

    // '"' -> 'a' -> 'p' pastes register a's content ('a') after the cursor
    update(&mut state, exec("\"")).unwrap();
    update(&mut state, exec("a")).unwrap();
    update(&mut state, exec("p")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        assert!(task_data.input_state().state().is_base());
        assert_eq!(
            task_data.session.playable().current_content(),
            "aalpha beta"
        );
    } else {
        panic!("Should be on Task screen (or completed) after the register sequence");
    }
}

#[test]
fn test_register_op_cancels_on_out_of_scope_operator() {
    // Register scope is limited to y/p/P/R/d/c; any other operator cancels
    // back to Base rather than executing a bare command.
    let scenario = create_test_scenario(
        "test_register_cancel",
        "hello",
        Pos::new(0, 0),
        "world",
        Pos::new(0, 0),
    );

    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    update(&mut state, exec("\"")).unwrap();
    update(&mut state, exec("a")).unwrap();
    // 'x' is not register-scoped - should cancel, not select anything
    update(&mut state, exec("x")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        assert!(task_data.input_state().state().is_base());
        assert_eq!(task_data.session.playable().current_content(), "hello");
    } else {
        panic!("Should be on Task screen");
    }
}

#[test]
fn test_command_line_goto_multi_key() {
    // ':' -> "goto 3" -> Enter assembles and executes ":goto 3" atomically.
    let scenario = create_test_scenario(
        "test_command_line",
        "line1\nline2\nline3\nline4",
        Pos::new(0, 0),
        "line1\nline2\nline3\nline4",
        Pos::new(2, 0),
    );

    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    update(&mut state, exec(":")).unwrap();
    if let TypedScreen::Task(task_data) = &state.screen {
        assert_eq!(task_data.input_state().pending_command_line(), Some(""));
    } else {
        panic!("Should be on Task screen");
    }

    for c in "goto 3".chars() {
        let owned = c.to_string();
        update(
            &mut state,
            Message::ExecuteCommand {
                keys: CanonicalKeys::parse(owned.clone()).unwrap().into(),
                typed: Cow::Owned(owned),
            },
        )
        .unwrap();
    }
    if let TypedScreen::Task(task_data) = &state.screen {
        assert_eq!(
            task_data.input_state().pending_command_line(),
            Some("goto 3")
        );
        // Nothing executed yet - the buffer only assembles until Enter
        assert_eq!(
            task_data.session.playable().current_cursor(),
            Pos::new(0, 0)
        );
    } else {
        panic!("Should be on Task screen");
    }

    update(&mut state, exec("Enter")).unwrap();

    // ':goto 3' reaches the target cursor exactly, so the scenario completes
    // immediately; the screen stays on Task for the success popup with the
    // session in its completed state.
    if let TypedScreen::Task(task_data) = &state.screen {
        assert!(task_data.input_state().state().is_base());
        assert_eq!(
            task_data.session.playable().current_cursor(),
            Pos::new(2, 0)
        );
    } else {
        panic!("Should be on Task screen (or completed) after ':goto 3'");
    }
}

#[test]
fn test_command_line_escape_cancels_buffer() {
    let scenario = create_test_scenario(
        "test_cmdline_cancel",
        "hello",
        Pos::new(0, 0),
        "world",
        Pos::new(0, 0),
    );

    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    update(&mut state, exec(":")).unwrap();
    update(&mut state, exec("g")).unwrap();
    update(&mut state, exec("Escape")).unwrap();

    if let TypedScreen::Task(task_data) = &state.screen {
        assert!(task_data.input_state().state().is_base());
        assert_eq!(task_data.session.playable().current_content(), "hello");
    } else {
        panic!("Should be on Task screen");
    }
}

/// #570 x #569: `Ctrl-c` on a Task screen toggles the comment of a select-all selection that
/// the edit then shrinks; the next key still runs against a valid selection.
#[test]
fn test_ctrl_c_toggle_comments_on_task_screen_keeps_the_selection_valid() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use helix_trainer::ui::handle_key_event;

    let scenario = create_test_scenario(
        "test_ctrl_c",
        "// a\n",
        Pos::new(0, 0),
        "unreachable",
        Pos::new(0, 0),
    );
    let mut state = create_test_app_state(vec![scenario]);
    start_scenario_from_menu(&mut state, 0).unwrap();

    let press = |state: &mut AppState, key: KeyEvent| {
        let message = handle_key_event(key, state).expect("key produces a message");
        update(state, message).unwrap();
    };
    press(
        &mut state,
        KeyEvent::new(KeyCode::Char('%'), KeyModifiers::NONE),
    );
    press(
        &mut state,
        KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
    );
    press(
        &mut state,
        KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE),
    );

    let TypedScreen::Task(task_data) = &state.screen else {
        panic!("expected the task screen");
    };
    assert_eq!(task_data.session.playable().current_content(), "a\n");
}

/// #717: `m i m` and `m a m` select the closest surrounding pair from the keyboard
#[test]
fn test_match_closest_pair_is_reachable_from_the_keyboard() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use helix_trainer::ui::handle_key_event;

    for (keys, expected) in [("lllmimd", "f()"), ("lllmamd", "f")] {
        let scenario = create_test_scenario(
            "test_closest_pair",
            "f(abcd)",
            Pos::new(0, 0),
            "unreachable",
            Pos::new(0, 0),
        );
        let mut state = create_test_app_state(vec![scenario]);
        start_scenario_from_menu(&mut state, 0).unwrap();

        for key in keys.chars() {
            let event = KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE);
            if let Some(message) = handle_key_event(event, &state) {
                update(&mut state, message).unwrap();
            }
        }

        let TypedScreen::Task(task_data) = &state.screen else {
            panic!("expected the task screen");
        };
        assert_eq!(
            task_data.session.playable().current_content(),
            expected,
            "{keys}"
        );
    }
}

/// #716: a count reaches `p` and `R` inside one edit, so one `u` removes all of it
#[test]
fn test_counted_paste_and_replace_apply_the_count_in_one_edit() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use helix_trainer::ui::handle_key_event;

    for (keys, expected) in [
        ("ey2R", "abab cd"),
        ("ey2p", "ababab cd"),
        ("ey2pu", "ab cd"),
    ] {
        let scenario = create_test_scenario(
            "test_counted_paste",
            "ab cd",
            Pos::new(0, 0),
            "unreachable",
            Pos::new(0, 0),
        );
        let mut state = create_test_app_state(vec![scenario]);
        start_scenario_from_menu(&mut state, 0).unwrap();

        for key in keys.chars() {
            let event = KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE);
            if let Some(message) = handle_key_event(event, &state) {
                update(&mut state, message).unwrap();
            }
        }

        let TypedScreen::Task(task_data) = &state.screen else {
            panic!("expected the task screen");
        };
        assert_eq!(
            task_data.session.playable().current_content(),
            expected,
            "{keys}"
        );
    }
}

/// #716: a counted command either repeats or ignores the count, as in Helix; never cancels.
#[test]
fn test_counted_commands_from_the_keyboard() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use helix_trainer::ui::handle_key_event;

    let paragraphs = "a\n\nb\n\nc";
    for (setup, cursor, keys, expected) in [
        ("ab cd", Pos::new(0, 0), "ey2P", "ababab cd"),
        ("ab cd", Pos::new(0, 0), "w2;d", "abcd"),
        ("ab cd", Pos::new(0, 0), "2%d", ""),
        ("ab cd", Pos::new(0, 0), "w2_d", " cd"),
        ("(ab)", Pos::new(0, 0), "2mmd", "(ab"),
        ("aa\nbb\ncc", Pos::new(0, 0), "2ged", "aa\nbb\nc"),
        // hx 25.07.1 leaves the last paragraph; `[pd` without a count leaves "a\n\nc"
        (paragraphs, Pos::new(4, 0), "2[pd", "c"),
        ("ab cd", Pos::new(0, 0), "w2ms(", "(ab )cd"),
    ] {
        let scenario = create_test_scenario(
            "test_counted_commands",
            setup,
            cursor,
            "unreachable",
            Pos::new(0, 0),
        );
        let mut state = create_test_app_state(vec![scenario]);
        start_scenario_from_menu(&mut state, 0).unwrap();

        for key in keys.chars() {
            let event = KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE);
            if let Some(message) = handle_key_event(event, &state) {
                update(&mut state, message).unwrap();
            }
        }

        let TypedScreen::Task(task_data) = &state.screen else {
            panic!("expected the task screen");
        };
        assert_eq!(
            task_data.session.playable().current_content(),
            expected,
            "{keys}"
        );
    }
}
