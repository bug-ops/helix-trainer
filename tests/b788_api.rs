//! P2-P4 batch, API the plan declares (#795 total `keys`, #803 typed performance point).
//! Does not compile until `input::typestate` is `helix::keys` and the point's fields are typed.

use helix_trainer::config::Difficulty;
use helix_trainer::helix::InsertInput;
use helix_trainer::helix::keys::{HandlerResult, InputStateMachine};
use helix_trainer::helix::normal_command::NormalCommand;
use helix_trainer::helix::registry::normal_registry;
use helix_trainer::learning::AttemptOutcome;
use helix_trainer::minigame::{Efficiency, PerformancePoint, Ratio};

/// Type the keys of `command` into a fresh machine and return what it executes.
fn retype(command: &NormalCommand) -> Option<NormalCommand> {
    let mut machine = InputStateMachine::new();
    let keys = command.keys();
    let last = keys.len().checked_sub(1)?;
    for (index, key) in keys.into_iter().enumerate() {
        if let HandlerResult::Execute(executed) = machine.process_key(key) {
            return (index == last).then_some(executed);
        }
    }
    None
}

#[test]
fn test_795_keys_of_every_argument_and_count_form_retype_the_command() {
    for text in [
        "3x", "3fa", "f\n", "f\t", "r\t", "r\n", "2G", "3gg", "\"ay", "\"a3p", "Q", "\"aq", "3q",
        "msa", "2md(", "mr([", "mi(", "2map", "3.",
    ] {
        let command = NormalCommand::parse(text).expect("known command");

        assert_eq!(retype(&command), Some(command.clone()), "{text:?}");
    }
}

#[test]
fn test_795_keys_of_every_registry_command_retype_it() {
    for meta in normal_registry().all_commands() {
        let Ok(command) = NormalCommand::parse(meta.key()) else {
            continue;
        };
        // Prompts and argument commands are not complete without their argument.
        if matches!(command, NormalCommand::Registered { .. }) {
            assert_eq!(retype(&command), Some(command.clone()), "{:?}", meta.key());
        }
    }
}

#[test]
fn test_795_insert_input_has_keys() {
    for input in ["a b", "\n", "\t", "Ctrl-w", "Escape"] {
        assert!(!InsertInput::parse(input).keys().is_empty(), "{input:?}");
    }
}

#[test]
fn test_803_performance_point_keeps_typed_values() {
    let point = PerformancePoint::new(
        AttemptOutcome::Succeeded,
        Ratio::new(0.25),
        Difficulty::Beginner,
        Efficiency::new(0.5),
    );

    let time_ratio: Ratio = point.time_ratio;
    let efficiency: Efficiency = point.efficiency;

    assert_eq!(time_ratio, Ratio::new(0.25));
    assert_eq!(efficiency, Efficiency::new(0.5));
}
