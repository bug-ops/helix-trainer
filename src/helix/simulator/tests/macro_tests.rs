//! Macro record/replay (`Q`/`q`) integration tests for `HelixSimulator`
//!
//! Verifies recording/replay through the real dispatch path
//! (`AnyModeSimulator::execute_command`), including the case that catches
//! mis-threading of the `macro_recorder` field through the Normal<->Insert
//! struct-literal sites: a macro spanning an insert excursion.

use crate::grammar::commands::*;
use crate::helix::error::SimulatorError;
use crate::helix::register::Register;
use crate::helix::simulator::{AnyModeSimulator, HelixSimulator};
use std::assert_matches;

#[test]
fn test_macro_toggle_recording_state() {
    let mut sim = AnyModeSimulator::new("hello".to_string());
    assert!(!sim.is_recording_macro());

    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
    assert!(sim.is_recording_macro());

    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
    assert!(!sim.is_recording_macro());
}

#[test]
fn test_macro_records_and_replays_insert_excursion() {
    let mut sim = AnyModeSimulator::new("ab\ncd".to_string());

    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap(); // Q: start
    assert!(sim.is_recording_macro());

    sim.execute_command(CMD_APPEND).unwrap(); // a: append after cursor, enters Insert
    sim.execute_command("!").unwrap(); // typed while Insert
    sim.execute_command(CMD_ESCAPE).unwrap(); // back to Normal
    sim.execute_command(CMD_MOVE_DOWN).unwrap(); // j
    sim.execute_command(CMD_GOTO_LINE_START).unwrap(); // gh - normalize column

    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap(); // Q: stop
    assert!(!sim.is_recording_macro());

    let state = sim.display();
    assert_eq!(state.content(), "a!b\ncd");

    // Replay from row 1 ("cd"), where the recording left the cursor.
    sim.execute_command(CMD_REPLAY_MACRO).unwrap(); // q

    let state = sim.display();
    assert_eq!(state.content(), "a!b\nc!d");
}

#[test]
fn test_macro_replay_noop_when_nothing_stored() {
    let mut sim = AnyModeSimulator::new("hello".to_string());
    let result = sim.execute_command(CMD_REPLAY_MACRO);
    assert!(result.is_ok());
    assert_eq!(sim.display().content(), "hello");
}

#[test]
fn test_macro_q_types_literal_char_in_insert_mode() {
    let mut sim = AnyModeSimulator::new(String::new());
    sim.execute_command(CMD_INSERT).unwrap(); // i: enter Insert mode
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap(); // 'Q' typed literally

    let state = sim.display();
    assert_eq!(state.content(), "Q");
    assert!(!sim.is_recording_macro());
}

#[test]
fn test_macro_replay_does_not_replay_its_own_toggle_commands() {
    let mut sim = AnyModeSimulator::new("abc".to_string());

    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap(); // Q: start
    sim.execute_command(CMD_MOVE_RIGHT).unwrap(); // only real command recorded
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap(); // Q: stop

    assert!(!sim.is_recording_macro());
    sim.execute_command(CMD_REPLAY_MACRO).unwrap(); // q: replay
    // If 'Q'/'q' had been captured into the macro, replaying it would
    // toggle recording back on.
    assert!(!sim.is_recording_macro());
}

/// Regression test: pressing `q` while recording a *different* macro must
/// not replay the previously-stored one. Before the fix, the document would
/// visibly change (the stored macro's effects applied via
/// `execute_macro_replay`) while `MacroRecorder::record` silently dropped
/// everything during the replay (`is_replaying == true`), so the
/// in-progress recording ended up containing neither the literal `q` nor
/// the replayed macro's expansion - a macro that doesn't match what was
/// seen on screen.
#[test]
fn test_macro_replay_is_noop_while_recording_a_different_macro() {
    let mut sim = AnyModeSimulator::new("xxxx".to_string());

    // Record and store macro A: delete one char.
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
    sim.execute_command(CMD_DELETE_SELECTION).unwrap();
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
    assert_eq!(sim.display().content(), "xxx");

    // Start recording macro B; press Q mid-recording.
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
    sim.execute_command(CMD_REPLAY_MACRO).unwrap(); // must be a no-op
    sim.execute_command(CMD_MOVE_RIGHT).unwrap();
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();

    // Document unchanged by the Q press - only the real B commands ran.
    assert_eq!(sim.display().content(), "xxx");

    // Replaying B (delete was NOT part of B, only the move) must not delete.
    sim.execute_command(CMD_REPLAY_MACRO).unwrap();
    assert_eq!(sim.display().content(), "xxx");
}

/// Documents an invariant relevant to the `execute_repeat_impl` two-arm
/// restore (S4/R3): a *stored* macro can never end mid-Insert with no
/// trailing Escape. `Q` only toggles recording while in Normal mode (see
/// `execute_command_any_mode`'s mode gate); pressed while in Insert mode it
/// is inserted as a literal character instead (`test_macro_q_types_literal_char_in_insert_mode`).
/// So the *only* way to stop a recording that entered Insert mode is to
/// `Escape` back to Normal first - and that `Escape` itself gets captured
/// by the recording tap (see `test_macro_records_and_replays_insert_excursion`).
/// A macro replay therefore can only end in Insert mode if a command
/// *within* the macro fails partway through, not from a "successfully
/// recorded, no trailing Escape" macro - that shape cannot be produced via
/// `Q`/`q` at all.
#[test]
fn test_q_while_insert_mode_does_not_stop_recording() {
    let mut sim = AnyModeSimulator::new(String::new());

    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap(); // Q: start
    sim.execute_command(CMD_APPEND).unwrap(); // a: enter Insert
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap(); // 'Q' typed literally, not a stop

    assert!(sim.is_insert_mode());
    assert!(sim.is_recording_macro()); // still recording - the toggle never fired
    assert_eq!(sim.display().content(), "Q");
}

#[test]
fn test_dot_repeat_while_recording_is_replayed_as_a_dot() {
    let mut sim = AnyModeSimulator::new("aaaa".to_string());

    // Prime the repeat buffer with an Insert session, outside recording.
    sim.execute_command(CMD_INSERT).unwrap();
    sim.execute_command("Z").unwrap();
    sim.execute_command(CMD_ESCAPE).unwrap();
    assert_eq!(sim.display().content(), "Zaaaa");

    // Record a macro consisting of just "." (repeat last insert).
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
    sim.execute_command(CMD_REPEAT).unwrap(); // expands to another insert
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();

    assert_eq!(sim.display().content(), "ZZaaaa");

    sim.execute_command(CMD_REPLAY_MACRO).unwrap();
    assert_eq!(sim.display().content(), "ZZZaaaa");
}

#[test]
fn test_macro_longer_than_one_hundred_commands_is_stored_whole() {
    const EXTRA_X: usize = 120;
    let mut sim = AnyModeSimulator::new(String::new());

    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
    sim.execute_command(CMD_INSERT).unwrap();
    for _ in 0..EXTRA_X {
        sim.execute_command("x").unwrap();
    }
    sim.execute_command(CMD_ESCAPE).unwrap();
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
    assert!(!sim.is_insert_mode());

    sim.execute_command(CMD_REPLAY_MACRO).unwrap();

    assert!(!sim.is_insert_mode());
    assert_eq!(sim.display().content().len(), 2 * EXTRA_X);
}

/// FR-128: a command that fails is reported to the caller and recording
/// continues. As in `hx` it is part of the macro; a string that names no
/// command types nothing.
#[test]
fn test_macro_recorder_reports_a_failed_command_and_drops_no_other() {
    let mut sim = AnyModeSimulator::new("abc".to_string());

    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
    sim.execute_command(CMD_MOVE_RIGHT).unwrap();
    assert!(sim.execute_command("not-a-command").is_err());
    assert_eq!(
        sim.execute_command("md("),
        Err(SimulatorError::SurroundPairNotFound)
    );
    assert!(sim.is_recording_macro());
    sim.execute_command(CMD_DELETE_SELECTION).unwrap();
    sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
    assert_eq!(sim.display().content(), "ac");

    sim.execute_command("\"@p").unwrap();
    assert_eq!(sim.display().content(), "aclmd(d");
}

/// FR-129: a recording that goes through Insert mode is closed by its
/// `Escape` whatever its length, so replay never leaves Insert mode behind.
#[test]
fn test_stored_macro_is_closed_in_normal_mode_for_any_length() {
    for typed in [0, 1, 99, 100, 101, 500] {
        let mut sim = AnyModeSimulator::new(String::new());

        sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
        sim.execute_command(CMD_INSERT).unwrap();
        for _ in 0..typed {
            sim.execute_command("x").unwrap();
        }
        sim.execute_command(CMD_ESCAPE).unwrap();
        sim.execute_command(CMD_TOGGLE_MACRO_RECORDING).unwrap();
        assert!(!sim.is_recording_macro(), "{typed} typed");

        sim.execute_command(CMD_REPLAY_MACRO).unwrap();

        assert!(!sim.is_insert_mode(), "{typed} typed");
        assert_eq!(sim.display().content().len(), 2 * typed, "{typed} typed");
    }
}

/// A simulator over `text` whose macro is what `keys` did.
fn with_macro(text: &str, keys: &[&str]) -> AnyModeSimulator {
    let mut sim = AnyModeSimulator::new(text.to_owned());
    for key in ["Q"].iter().chain(keys).chain(&["Q"]) {
        sim.execute_command(key).unwrap();
    }
    sim
}

fn assert_over_budget(sim: &mut AnyModeSimulator, replay: &str) {
    let before = sim.to_snapshot();
    assert_eq!(
        sim.execute_command(replay),
        Err(SimulatorError::ReplayBudgetExceeded { max: 10_000 })
    );
    assert_eq!(sim.to_snapshot(), before);
}

#[test]
fn a_replay_of_exactly_the_budget_runs_and_one_repetition_more_is_refused() {
    // Twenty operations per repetition, five of them inserting a character.
    let keys = ["i", "x", CMD_ESCAPE, "l"].repeat(5);
    let mut sim = with_macro("", &keys);
    sim.execute_command("500q").unwrap();
    assert_eq!(sim.display().content().len(), 5 + 500 * 5);

    assert_over_budget(&mut sim, "501q");
}

#[test]
fn the_budget_counts_what_a_dot_repeat_runs() {
    // One `99.` runs 297 steps.
    let mut sim = with_macro("", &["i", "x", CMD_ESCAPE, "99."]);

    assert_over_budget(&mut sim, "34q");
}

#[test]
fn each_register_keeps_its_own_macro_and_at_is_the_bare_one() {
    let mut sim = AnyModeSimulator::new("abcdefgh".to_owned());
    for key in ["\"aQ", CMD_DELETE_SELECTION, "Q", "Q", "l", "Q"] {
        sim.execute_command(key).unwrap();
    }
    assert_eq!(sim.display().content(), "bcdefgh");

    sim.execute_command("\"aq").unwrap();
    assert_eq!(sim.display().content(), "bdefgh");
    sim.execute_command("\"@q").unwrap();
    sim.execute_command("\"a2q").unwrap();
    assert_eq!(sim.display().content(), "bdgh");
}

#[test]
fn a_recording_is_register_text_that_pastes() {
    let mut sim = with_macro("abc\n", &[CMD_INSERT, "- ", CMD_ESCAPE]);

    sim.execute_command("\"@p").unwrap();

    assert!(
        sim.display().content().contains("i<minus><space><esc>"),
        "{:?}",
        sim.display().content()
    );
}

/// A Normal-mode simulator over `text` with `values` in register `a`.
fn with_register(text: &str, values: &[&str]) -> AnyModeSimulator {
    let mut sim = HelixSimulator::new(text.to_owned());
    sim.registers.set_values(
        Register::from('a').write_target().unwrap(),
        values.iter().map(ToString::to_string).collect(),
    );
    AnyModeSimulator::Normal(sim)
}

#[test]
fn register_text_is_typed_key_by_key() {
    for (keys, expected) in [
        ("xd", "cd\n"),
        ("i-<gt><esc>", "->ab\ncd\n"),
        ("<down>d", "ab\nd\n"),
    ] {
        let mut sim = with_register("ab\ncd\n", &[keys]);
        sim.execute_command("\"aq").unwrap();
        assert_eq!(sim.display().content(), expected, "{keys}");
    }
}

#[test]
fn a_register_with_several_values_runs_nothing() {
    let mut sim = with_register("abc", &["d", "d"]);

    sim.execute_command("\"aq").unwrap();

    assert_eq!(sim.display().content(), "abc");
}

#[test]
fn unreadable_key_text_is_refused_and_runs_nothing() {
    let mut sim = with_register("abc", &["d<nope>"]);

    assert_eq!(
        sim.execute_command("\"aq"),
        Err(SimulatorError::InvalidMacro)
    );
    assert_eq!(sim.display().content(), "abc");
}

#[test]
fn macro_keys_inside_a_replay_do_nothing() {
    let mut sim = with_register("abcd", &["Qq\"aqd"]);

    sim.execute_command("\"aq").unwrap();

    assert_eq!(sim.display().content(), "bcd");
    assert!(!sim.is_recording_macro());
}

#[test]
fn a_sequence_left_open_at_the_end_of_a_replay_is_dropped() {
    let mut sim = with_register("abcd", &["dr"]);
    sim.execute_command("\"aq").unwrap();

    sim.execute_command("d").unwrap();

    assert_eq!(sim.display().content(), "cd");
}

#[test]
fn a_recording_stops_into_the_register_it_started_in() {
    let mut sim = AnyModeSimulator::new("abc".to_owned());
    for key in ["\"aQ", CMD_DELETE_SELECTION, "\"bQ", "\"bq"] {
        sim.execute_command(key).unwrap();
    }
    assert!(!sim.is_recording_macro());
    assert_eq!(sim.display().content(), "bc");

    sim.execute_command("\"aq").unwrap();
    assert_eq!(sim.display().content(), "c");
}

#[test]
fn a_read_only_register_cannot_be_recorded_into() {
    let mut sim = AnyModeSimulator::new("abc".to_owned());

    assert_matches!(
        sim.execute_command("\"%Q"),
        Err(SimulatorError::ReadOnlyRegister { .. })
    );

    assert!(!sim.is_recording_macro());
}

#[test]
fn a_counted_named_replay_is_held_to_the_budget() {
    let mut sim = AnyModeSimulator::new(String::new());
    let keys = ["i", "x", CMD_ESCAPE, "l"].repeat(5);
    for key in ["\"aQ"].iter().chain(&keys).chain(&["Q"]) {
        sim.execute_command(key).unwrap();
    }

    assert_over_budget(&mut sim, "\"a501q");
}
