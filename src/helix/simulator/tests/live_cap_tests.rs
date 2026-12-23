//! The live document cap: a refused command leaves no trace

use crate::helix::register::Register;
use crate::helix::simulator::{AnyModeSimulator, SimulatorError};
use crate::limits::MAX_LIVE_DOCUMENT_CHARS;

const LINE_CHARS: usize = 100_000;

/// Everything a refused command must leave as it was.
#[derive(Debug, PartialEq)]
struct State {
    content: String,
    selection: helix_core::Selection,
    history: usize,
    redo: usize,
    register: Option<Vec<String>>,
    recorded: Option<Vec<String>>,
}

fn state(sim: &AnyModeSimulator) -> State {
    let AnyModeSimulator::Normal(sim) = sim else {
        panic!("the commands under test stay in Normal mode");
    };
    State {
        content: sim.doc.to_string(),
        selection: sim.selection.clone(),
        history: sim.history.len(),
        redo: sim.redo_stack.len(),
        register: sim
            .registers
            .get_values(Register::Unnamed)
            .map(<[String]>::to_vec),
        recorded: sim
            .registers
            .get_values(Register::MACRO)
            .map(<[String]>::to_vec),
    }
}

fn run(sim: &mut AnyModeSimulator, commands: &[&str]) {
    for command in commands {
        sim.execute_command(command).unwrap();
    }
}

fn one_long_line() -> AnyModeSimulator {
    AnyModeSimulator::new(format!("{}\n", "a".repeat(LINE_CHARS - 1)))
}

#[track_caller]
fn assert_refused_with(sim: &mut AnyModeSimulator, command: &str, error: SimulatorError) {
    let before = state(sim);
    assert_eq!(sim.execute_command(command), Err(error));
    assert_eq!(state(sim), before);
}

#[track_caller]
fn assert_refused(sim: &mut AnyModeSimulator, command: &str) {
    let error = SimulatorError::DocumentTooLarge {
        max: MAX_LIVE_DOCUMENT_CHARS,
    };
    assert_refused_with(sim, command, error);
}

#[test]
fn a_replay_that_runs_out_of_steps_is_undone_whole() {
    let mut sim = AnyModeSimulator::new("abc\n".to_string());
    // The macro is the three keys of `99.`, which run 297 steps.
    run(&mut sim, &["i", "x", "Escape", "Q", "99.", "Q"]);

    assert_refused_with(
        &mut sim,
        "34q",
        SimulatorError::ReplayBudgetExceeded { max: 10_000 },
    );

    let chars = sim.display().content().chars().count();
    run(&mut sim, &["q"]);
    assert_eq!(sim.display().content().chars().count(), chars + 99);
}

#[test]
fn a_macro_replay_refused_at_its_second_paste_is_undone_whole() {
    let mut sim = one_long_line();
    run(&mut sim, &["%", "y", "p", "Q", "%", "y", "p", "Q"]);

    assert_refused(&mut sim, "2q");
}

#[test]
fn a_counted_paste_over_the_cap_is_refused_before_it_is_built() {
    let mut sim = one_long_line();
    run(&mut sim, &["%", "y", "p", "%", "y"]);

    assert_refused(&mut sim, "999p");
    assert_refused(&mut sim, "999R");
}

#[test]
fn aligning_behind_wide_tabs_is_refused_before_the_padding_is_built() {
    let content = format!("{}x\n{}", "\t".repeat(200_000), "x\n".repeat(400));
    let mut sim = AnyModeSimulator::new(content);
    run(&mut sim, &["%", "Alt-s"]);

    assert_refused(&mut sim, "&");
}

#[test]
fn enter_copying_a_long_indent_to_many_cursors_is_refused() {
    let content = format!("{}{}\n", " ".repeat(100_000), "a ".repeat(2_000));
    let mut sim = AnyModeSimulator::new(content.clone());
    run(&mut sim, &["%", "s a", "i"]);

    assert_eq!(
        sim.execute_command("\n"),
        Err(SimulatorError::DocumentTooLarge {
            max: MAX_LIVE_DOCUMENT_CHARS
        })
    );
    assert_eq!(sim.display().content(), content);
}

#[test]
fn a_counted_dot_repeat_over_the_cap_is_undone_whole() {
    let mut sim = AnyModeSimulator::new(format!("{}\n", "a".repeat(MAX_LIVE_DOCUMENT_CHARS - 10)));
    run(&mut sim, &["i", "b", "b", "b", "Escape"]);

    assert_refused(&mut sim, "999.");
}
