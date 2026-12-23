//! Command execution and dispatch

pub mod clipboard;
pub mod editing;
pub mod movement;
pub mod search;
pub mod select_mode;
pub mod selection;
pub mod view;

use std::num::NonZeroUsize;

use super::{AnyModeSimulator, HelixSimulator, InsertEntryCommand, InsertMode, NormalMode};
use crate::grammar::commands::CMD_COMMAND_LINE;
use crate::grammar::find::{FindDirection, FindKind};
use crate::helix::InsertInput;
use crate::helix::RecordedAction;
use crate::helix::error::SimulatorError;
use crate::helix::macro_recorder::check_replay_budget;
use crate::helix::normal_command::{
    MacroOp, NormalCommand, PromptKind, RegisterOp, SurroundOp, TextObjectScope,
};
use crate::helix::register::Register;
use crate::helix::registry::{CountBehavior, normal_registry};
use crate::helix::repeat::{InsertAction, Movement};

type ArrowStep = fn(&mut HelixSimulator<InsertMode>, usize) -> Result<(), SimulatorError>;

/// The cursor motion of an Insert-mode arrow key.
fn arrow_step(movement: Movement) -> ArrowStep {
    match movement {
        Movement::Left => movement::move_left,
        Movement::Right => movement::move_right,
        Movement::Up => movement::move_up,
        Movement::Down => movement::move_down,
    }
}

fn execute_insert_mode_command_internal(
    sim: &mut HelixSimulator<InsertMode>,
    input: &InsertInput,
) -> Result<(), SimulatorError> {
    match input {
        InsertInput::Escape => {
            if !sim.is_repeating {
                let session = sim.repeat_buffer.insert_recorder_mut().finish();
                sim.repeat_buffer.set_last_insert(session);
            }
            Ok(())
        }
        InsertInput::Key(InsertAction::Move(movement)) => {
            let result = arrow_step(*movement)(sim, 1);
            if result.is_ok() {
                sim.session.drop_entry_ranges(&sim.selection);
                if !sim.is_repeating {
                    sim.repeat_buffer
                        .insert_recorder_mut()
                        .record_movement(*movement);
                }
            }
            result
        }
        InsertInput::Key(InsertAction::Edit(command)) => {
            let result = sim.apply_insert_command(*command);
            if result.is_ok() && !sim.is_repeating {
                sim.repeat_buffer
                    .insert_recorder_mut()
                    .record_edit(*command);
            }
            result
        }
        InsertInput::Text(text) => {
            let result = sim.insert_text(text);
            if result.is_ok() && !sim.is_repeating {
                for ch in text.chars() {
                    sim.repeat_buffer.insert_recorder_mut().record_char(ch);
                }
            }
            result
        }
    }
}

/// Run one parsed Normal-mode command against a Normal-mode simulator.
///
/// Mode transitions, `.`, macros and counts are the business of
/// [`execute_normal_any_mode`]; this is the exhaustive dispatch of what a
/// command does to the document.
pub(super) fn execute_normal_mode_command(
    sim: &mut HelixSimulator<NormalMode>,
    command: &NormalCommand,
) -> Result<(), SimulatorError> {
    match command {
        NormalCommand::Registered {
            command,
            count: None,
        } => normal_registry().execute(sim, command.key()).map(drop),
        NormalCommand::Registered {
            command,
            count: Some(count),
        } => normal_registry().execute_counted(sim, command.key(), *count),
        NormalCommand::InsertEntry(InsertEntryCommand::Change { register, count }) => {
            sim.change_yanking(*register, *count)
        }
        NormalCommand::InsertEntry(InsertEntryCommand::ChangeNoYank { count }) => {
            sim.change_selection_impl(None, *count)
        }
        NormalCommand::InsertEntry(entry) => normal_registry()
            .execute(sim, &entry.uncounted().command())
            .map(drop),
        NormalCommand::Macro(op) => normal_registry().execute(sim, op.key()).map(drop),
        NormalCommand::Repeat { .. } | NormalCommand::Escape => Ok(()),
        NormalCommand::Find { motion, ch, count } => {
            let count = count.map_or(1, NonZeroUsize::get);
            match (motion.kind(), motion.direction()) {
                (FindKind::Find, FindDirection::Forward) => {
                    movement::find_next_char(sim, *ch, count)
                }
                (FindKind::Find, FindDirection::Backward) => {
                    movement::find_prev_char(sim, *ch, count)
                }
                (FindKind::Till, FindDirection::Forward) => {
                    movement::till_next_char(sim, *ch, count)
                }
                (FindKind::Till, FindDirection::Backward) => {
                    movement::till_prev_char(sim, *ch, count)
                }
            }
        }
        // Bare `G` is `goto_line`, a no-op without a count in helix-term 25.07.1.
        NormalCommand::GotoLine { count } => {
            if let Some(count) = count {
                movement::goto_line(sim, *count);
            }
            Ok(())
        }
        NormalCommand::Replace(ch) => sim.replace_char(*ch),
        NormalCommand::Surround(SurroundOp::Add(ch)) => editing::surround_selection(sim, *ch),
        NormalCommand::Surround(SurroundOp::Delete { pair, count }) => {
            editing::delete_surround(sim, *pair, count.unwrap_or(NonZeroUsize::MIN))
        }
        NormalCommand::Surround(SurroundOp::Replace { from, to, count }) => {
            editing::replace_surround(sim, *from, *to, count.unwrap_or(NonZeroUsize::MIN))
        }
        NormalCommand::TextObject {
            scope: TextObjectScope::Around,
            object,
            count,
        } => editing::select_around_textobject(sim, *object, count.unwrap_or(NonZeroUsize::MIN)),
        NormalCommand::TextObject {
            scope: TextObjectScope::Inside,
            object,
            count,
        } => editing::select_inside_textobject(sim, *object, count.unwrap_or(NonZeroUsize::MIN)),
        NormalCommand::Register { register, op } => {
            let register = *register;
            let once = NonZeroUsize::MIN;
            match *op {
                RegisterOp::Yank => clipboard::yank_to_register(sim, register),
                RegisterOp::PasteAfter { count } => {
                    clipboard::paste_after_from_register(sim, register, count.unwrap_or(once))
                }
                RegisterOp::PasteBefore { count } => {
                    clipboard::paste_before_from_register(sim, register, count.unwrap_or(once))
                }
                RegisterOp::ReplaceWithYanked { count } => {
                    let count = count.unwrap_or(once);
                    editing::replace_with_yanked_from_register(sim, register, count)
                }
                RegisterOp::Delete => editing::delete_selection_from_register(sim, register),
            }
        }
        // The regex and search prompts assemble the command atomically, so
        // the pattern keeps its spaces.
        NormalCommand::Prompt { kind, pattern } => match kind {
            PromptKind::SelectRegex => selection::select_regex(sim, pattern),
            PromptKind::SplitSelection => selection::split_selection(sim, pattern),
            PromptKind::KeepSelections => selection::keep_selections_regex(sim, pattern),
            PromptKind::RemoveSelections => selection::remove_selections_regex(sim, pattern),
            PromptKind::Search => search::search_pattern_forward(sim, pattern),
            PromptKind::SearchBackward => search::search_pattern_backward(sim, pattern),
        },
        NormalCommand::CommandLine(command_line) => command_line.execute(sim),
    }
}

/// Start the Insert recording that `Escape` finishes and `.` replays.
/// Nothing is recorded while a `.` replay is running. A change is replayed into
/// the unnamed register, as hx replays with no register selected.
pub(super) fn record_insert_entry(sim: &mut HelixSimulator<NormalMode>, entry: InsertEntryCommand) {
    let entry = match entry {
        InsertEntryCommand::Change { count, .. } => InsertEntryCommand::Change {
            register: Register::Unnamed,
            count,
        },
        other => other,
    };
    if !sim.is_repeating {
        sim.repeat_buffer.insert_recorder_mut().start(Some(entry));
    }
}

/// Hand the simulator to `run` by value, so a command can change its mode.
///
/// The placeholder only lives while `run` does; `begin_insert` and
/// `exit_insert_mode` consume the simulator, which a `&mut` cannot give up.
fn transition<R>(
    sim: &mut AnyModeSimulator,
    run: impl FnOnce(AnyModeSimulator) -> (R, AnyModeSimulator),
) -> R {
    let placeholder = AnyModeSimulator::Normal(HelixSimulator::new(String::new()));
    let (result, next) = run(std::mem::replace(sim, placeholder));
    *sim = next;
    match sim {
        AnyModeSimulator::Normal(normal_sim) => view::ensure_cursor_in_view(normal_sim),
        AnyModeSimulator::Insert(insert_sim) => view::ensure_cursor_in_view(insert_sim),
    }
    result
}

/// Run `run` on a Normal-mode simulator wrapped as an [`AnyModeSimulator`].
fn on_any_mode(
    normal_sim: HelixSimulator<NormalMode>,
    run: impl FnOnce(&mut AnyModeSimulator) -> Result<(), SimulatorError>,
) -> (Result<(), SimulatorError>, AnyModeSimulator) {
    let mut sim = AnyModeSimulator::Normal(normal_sim);
    (run(&mut sim), sim)
}

/// Run a command string: parsed in Normal mode, typed text in Insert mode.
pub(super) fn execute_command_any_mode(
    sim: &mut AnyModeSimulator,
    cmd: &str,
) -> Result<(), SimulatorError> {
    run_input(sim, cmd, || InsertInput::parse(cmd))
}

/// Run an Insert-mode input; a Normal-mode simulator takes the command its text names.
pub(super) fn execute_insert_any_mode(
    sim: &mut AnyModeSimulator,
    input: &InsertInput,
) -> Result<(), SimulatorError> {
    run_input(sim, input.command(), || input.clone())
}

fn run_input(
    sim: &mut AnyModeSimulator,
    cmd: &str,
    insert_input: impl FnOnce() -> InsertInput,
) -> Result<(), SimulatorError> {
    transition(sim, |sim| match sim {
        AnyModeSimulator::Normal(normal_sim) => match NormalCommand::parse(cmd) {
            Ok(command) => run_normal(normal_sim, &command),
            Err(error) => (Err(error), AnyModeSimulator::Normal(normal_sim)),
        },
        AnyModeSimulator::Insert(insert_sim) => run_insert(insert_sim, &insert_input()),
    })
}

/// Run `run` once per count, once without a prefix.
fn repeat_times(
    count: Option<NonZeroUsize>,
    mut run: impl FnMut() -> Result<(), SimulatorError>,
) -> Result<(), SimulatorError> {
    (0..count.map_or(1, NonZeroUsize::get)).try_for_each(|_| run())
}

/// Run a parsed Normal-mode command, handling counts, `.`, macros and the
/// transition into Insert mode.
///
/// A simulator that is already in Insert mode takes the command as the text
/// it would be typed as.
pub(super) fn execute_normal_any_mode(
    sim: &mut AnyModeSimulator,
    command: &NormalCommand,
) -> Result<(), SimulatorError> {
    transition(sim, |sim| match sim {
        AnyModeSimulator::Normal(normal_sim) => run_normal(normal_sim, command),
        AnyModeSimulator::Insert(insert_sim) => {
            run_insert(insert_sim, &InsertInput::from_command(command))
        }
    })
}

fn run_normal(
    mut normal_sim: HelixSimulator<NormalMode>,
    command: &NormalCommand,
) -> (Result<(), SimulatorError>, AnyModeSimulator) {
    match command {
        NormalCommand::Repeat { count } => {
            return on_any_mode(normal_sim, |sim| {
                repeat_times(*count, || sim.execute_repeat())
            });
        }
        NormalCommand::Macro(MacroOp::ToggleRecording { register }) => {
            let result = normal_sim.toggle_macro_recording(*register);
            return (result, AnyModeSimulator::Normal(normal_sim));
        }
        NormalCommand::Macro(MacroOp::Replay { register, count }) => {
            // `q` while recording is a no-op, not a replay: the recording tap
            // below is skipped while `execute_macro_replay` sets
            // `is_replaying`, so replayed effects would apply to the document
            // while silently NOT being captured into the macro currently being
            // recorded - a training tool producing a macro that doesn't match
            // what the user watched happen on screen. See `macro_recorder.rs`
            // module docs.
            if normal_sim.is_recording_macro() {
                return (Ok(()), AnyModeSimulator::Normal(normal_sim));
            }
            // Read once, so every repetition runs what the key press found.
            let actions = normal_sim
                .registers
                .get_macro(*register)
                .unwrap_or_default()
                .to_vec();
            // Checked once for the whole key press, so a refusal changes nothing.
            if let Err(error) = check_replay_budget(actions.len(), *count) {
                return (Err(error), AnyModeSimulator::Normal(normal_sim));
            }
            return on_any_mode(normal_sim, |sim| {
                repeat_times(*count, || sim.execute_macro_replay(&actions))
            });
        }
        NormalCommand::Registered {
            command: registered,
            count: Some(count),
        } => {
            let uncounted = command.uncounted();
            match normal_registry().count_behavior(*registered) {
                // Handled by the Select-mode rules on the common path below
                CountBehavior::Repeat
                    if normal_sim.select_mode
                        && select_mode::counted_vertical_motion(command).is_some() => {}
                CountBehavior::Repeat => {
                    return on_any_mode(normal_sim, |sim| {
                        for _ in 0..count.get() {
                            execute_normal_any_mode(sim, &uncounted)?;
                            // A command that entered Insert mode must not run again as typed text.
                            if matches!(sim, AnyModeSimulator::Insert(_)) {
                                break;
                            }
                        }
                        Ok(())
                    });
                }
                CountBehavior::Ignore => {
                    return on_any_mode(normal_sim, |sim| execute_normal_any_mode(sim, &uncounted));
                }
                // The handler takes the count, on the common path below
                CountBehavior::Native => {}
            }
        }
        _ => {}
    }

    let (result, mut new_sim) = if let NormalCommand::InsertEntry(entry) = command {
        match normal_sim.begin_insert(*entry) {
            Ok(insert_sim) => (Ok(()), AnyModeSimulator::Insert(insert_sim)),
            Err(failed) => {
                let (normal_sim, error) = *failed;
                (Err(error), AnyModeSimulator::Normal(normal_sim))
            }
        }
    } else {
        let result = select_mode::execute(&mut normal_sim, command);
        (result, AnyModeSimulator::Normal(normal_sim))
    };

    // A failed command is not recorded, except where hx carries on: the pair may exist on replay.
    // `record_macro_action` is a no-op unless recording and not itself replaying.
    if result.as_ref().err().is_none_or(macro_carries_on) {
        new_sim.record_macro_action(|| RecordedAction::Command(command.clone()));
    }
    (result, new_sim)
}

/// Whether hx only reports `error` in its status line, so a macro records and replays past it.
pub(super) fn macro_carries_on(error: &SimulatorError) -> bool {
    matches!(
        error,
        SimulatorError::SurroundPairNotFound
            | SimulatorError::SurroundAmbiguousCursor
            | SimulatorError::SurroundCursorOverlap
    )
}

/// Run `input` against an Insert-mode simulator.
pub(super) fn run_insert(
    mut insert_sim: HelixSimulator<InsertMode>,
    input: &InsertInput,
) -> (Result<(), SimulatorError>, AnyModeSimulator) {
    let cmd = input.command();
    let (result, mut new_sim) = if matches!(input, InsertInput::Text(_))
        && cmd.len() > 1
        && cmd.starts_with(CMD_COMMAND_LINE)
    {
        // Command-line strings are assembled by `CommandLinePending` in
        // Normal mode only; guarded here too so an *assembled* `:`-prefixed
        // string (e.g. ":goto 3") can never be inserted as literal text.
        // `cmd.len() > 1` matters: insert mode delivers every typed
        // character as its own one-char command, so without this a
        // literal ':' keystroke (len 1) would hit this arm and be
        // rejected instead of inserted.
        (
            Err(SimulatorError::CommandLineInInsertMode),
            AnyModeSimulator::Insert(insert_sim),
        )
    } else {
        let result = execute_insert_mode_command_internal(&mut insert_sim, input);
        if result.is_ok() && *input == InsertInput::Escape {
            (
                result,
                AnyModeSimulator::Normal(insert_sim.exit_insert_mode()),
            )
        } else {
            (result, AnyModeSimulator::Insert(insert_sim))
        }
    };

    if result.is_ok() {
        new_sim.record_macro_action(|| RecordedAction::Insert(input.clone()));
    }
    (result, new_sim)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helix::Language;
    use std::assert_matches;

    /// Parse and run `cmd` against a Normal-mode simulator, without counts.
    fn execute_normal_mode_command_internal(
        sim: &mut HelixSimulator<NormalMode>,
        cmd: &str,
    ) -> Result<(), SimulatorError> {
        execute_normal_mode_command(sim, &NormalCommand::parse(cmd)?)
    }

    #[test]
    fn a_registered_count_is_for_the_any_mode_dispatcher_only() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("abc".to_string());

        assert_matches!(
            execute_normal_mode_command_internal(&mut sim, "2h"),
            Err(SimulatorError::CountNotAccepted)
        );
    }

    /// The text after `keys` on a fresh simulator over `text`.
    fn after(text: &str, keys: &[&str]) -> String {
        let mut sim = AnyModeSimulator::new(text.to_owned());
        for key in keys {
            sim.execute_command(key)
                .unwrap_or_else(|error| panic!("{key} on {text:?}: {error}"));
        }
        sim.display().content()
    }

    /// The text after `keys` on a fresh simulator over `text`, errors left unreported as in hx.
    fn after_ignoring_errors(text: &str, keys: &[&str]) -> String {
        let mut sim = AnyModeSimulator::new(text.to_owned());
        for key in keys {
            let _ = sim.execute_command(key);
        }
        sim.display().content()
    }

    /// Expected texts are what hx 25.07.1 saves for the same keys.
    #[test]
    fn a_missing_surround_pair_does_not_stop_a_macro() {
        let while_replaying = ["l", "Q", "md(", "~", "Q", "fb", ";", "q"];
        assert_eq!(after("(a) bcd", &while_replaying[..6]), "A bcd");
        let mut sim = AnyModeSimulator::new("(a) bcd".to_owned());
        for key in while_replaying {
            sim.execute_command(key)
                .unwrap_or_else(|error| panic!("{key}: {error}"));
        }
        assert_eq!(sim.display().content(), "A Bcd");

        let while_recording = ["Q", "md(", "Q", "fa", ";", "q"];
        assert_eq!(after_ignoring_errors("bcd (a)", &while_recording), "bcd a");

        let ambiguous = ["Q", "md\"", "~", "Q", "q"];
        assert_eq!(after_ignoring_errors("\"a", &ambiguous), "\"a");
    }

    /// Expected texts are what hx 25.07.1 saves for the same keys.
    #[test]
    fn counted_match_commands_match_hx() {
        let nested = ["l", "l"];
        let surrounded = ["l", "l", "l"];
        let cases: [(&str, &[&str], &str, &str); 13] = [
            ("((a))", &nested, "2mi(", "()"),
            ("((a))", &nested, "2ma(", ""),
            ("((a))", &nested, "9mi(", "(())"),
            ("((a))", &nested, "2mim", "()"),
            ("((a))", &nested, "2mam", ""),
            ("aa bb cc", &[], "2miw", " bb cc"),
            ("a\n\nb\n\nc\n", &[], "2mip", "\nc\n"),
            ("a\n\nb\n\nc\n", &[], "2map", "c\n"),
            ("\"a \"b\" c\"", &["f\"", ";", "l"], "2mi\"", "\"\""),
            ("(x(a)y)", &surrounded, "2md(", "x(a)y"),
            ("(x(a)y)", &surrounded, "1md(", "(xay)"),
            ("(x(a)y)", &surrounded, "2mr([", "[x(a)y]"),
            ("abc", &[], "2ms(", "(a)bc"),
        ];
        for (text, setup, command, expected) in cases {
            let mut keys = setup.to_vec();
            keys.push(command);
            if command.contains("mi") || command.contains("ma") {
                keys.push("d");
            }
            assert_eq!(after(text, &keys), expected, "{text:?} {command}");
        }
    }

    /// A missing Nth pair is an error that leaves the text, as in hx.
    #[test]
    fn surround_without_the_nth_pair_fails_and_changes_nothing() {
        for (text, command) in [
            ("(x(a)y)", "9md("),
            ("(x(a)y)", "9mr(["),
            ("abc", "md("),
            ("\"abc\"", "md\""),
        ] {
            let mut sim = AnyModeSimulator::new(text.to_owned());
            assert_matches!(
                sim.execute_command(command),
                Err(SimulatorError::SurroundPairNotFound | SimulatorError::SurroundAmbiguousCursor),
                "{text:?} {command}"
            );
            assert_eq!(sim.display().content(), text, "{command}");
        }
    }

    /// `mm` off a bracket goes to the closing bracket of the enclosing pair, once.
    #[test]
    fn match_brackets_inside_a_pair_matches_hx() {
        for (text, keys, expected) in [
            ("foo(bar)", &["fa", ";", "mm", "d"][..], "foo(bar"),
            ("(a(b)c)", &["fc", ";", "mm", "d"], "(a(b)c"),
            ("(x(ab))", &["fa", ";", "2mm", "d"], "(x(ab)"),
            ("ab (c)", &["l", "mm", "d"], "a (c)"),
            (
                "fn g() { |x| -> u8 { 1 }; }",
                &["f>", ";", "mm", "d"],
                "fn g() { |x| -> u8 { 1 }; ",
            ),
            ("{ ( x }", &["f(", ";", "mm", "d"], "{ ( x "),
            ("(ab) [cd]", &["x", "s a|c", "mm", "d"], "(ab [cd"),
            ("foo(bar)", &["fa", "v", "mm", "d"], ""),
        ] {
            assert_eq!(after(text, keys), expected, "{text:?} {keys:?}");
        }
    }

    #[test]
    fn a_match_command_without_its_object_keeps_every_cursor() {
        for object in ["mi(", "ma\"", "mim", "mam"] {
            assert_eq!(after("ab\ncd", &["C", object, "d"]), "b\nd", "{object}");
        }
    }

    /// Quadratic pair lookup took seconds here.
    #[test]
    #[cfg_attr(miri, ignore = "wall-clock bound")]
    fn match_brackets_leaves_deeply_nested_angle_brackets_quickly() {
        let text = format!("({}a{})", "<".repeat(500), ">".repeat(500));
        let started = std::time::Instant::now();
        assert_eq!(
            after(&text, &["fa", ";", "mm", "d"]),
            text.replacen('>', "", 1),
            "mm goes to the innermost `>`"
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    proptest::proptest! {
        /// Counted pair lookups and `mm` never fail except for a missing pair.
        #[test]
        fn counted_match_commands_only_miss_pairs(
            text in "[ab()\\[\\]{}<>\"'`/*#=;:.|& \n-]{0,24}",
            language in proptest::sample::select(vec![Language::Rs, Language::Py, Language::Md]),
            moves in 0usize..24,
            count in 1usize..=999,
            command in proptest::sample::select(vec![
                "mi(", "ma\"", "mip", "map", "mim", "mam", "md(", "md\"", "mdm", "mr([", "mrm{", "mm",
            ]),
        ) {
            let mut sim = AnyModeSimulator::new(text).with_language(language);
            for _ in 0..moves {
                sim.execute_command("l").unwrap();
            }
            let result = sim.execute_command(&format!("{count}{command}"));
            proptest::prop_assert!(matches!(
                result,
                Ok(())
                    | Err(SimulatorError::SurroundPairNotFound
                        | SimulatorError::SurroundAmbiguousCursor)
            ), "{result:?}");
        }
    }

    // Register and command-line dispatch regression tests
    mod register_and_command_line_dispatch_tests {
        use super::*;
        use crate::helix::simulator::{AnyModeSimulator, HelixSimulator, NormalMode};

        #[test]
        fn insert_mode_literal_colon_is_inserted_not_rejected() {
            // Regression: the insert-mode ':' guard must only reject an
            // *assembled* command-line string (len > 1), not a single typed
            // ':' character, which insert mode delivers as its own one-char
            // command.
            let mut sim = AnyModeSimulator::Insert(
                HelixSimulator::<NormalMode>::new(String::new()).enter_insert_mode(),
            );
            sim.execute_command(":").unwrap();
            assert_eq!(sim.display().content(), ":");
        }

        #[test]
        fn insert_mode_assembled_command_line_is_rejected() {
            let mut sim = AnyModeSimulator::Insert(
                HelixSimulator::<NormalMode>::new(String::new()).enter_insert_mode(),
            );
            assert_matches!(
                sim.execute_command(":goto 3"),
                Err(SimulatorError::CommandLineInInsertMode)
            );
        }

        /// Named-register round-trip for `P` (paste before), not just `y`/`p`.
        #[test]
        fn register_paste_before_with_explicit_named_register() {
            let mut sim: HelixSimulator<NormalMode> =
                HelixSimulator::new("hello world".to_string());
            sim.selection = helix_core::Selection::single(0, 5); // "hello"

            execute_normal_mode_command_internal(&mut sim, "\"ay").unwrap(); // register a = "hello"

            sim.selection = helix_core::Selection::point(6); // on 'w' in "world"
            execute_normal_mode_command_internal(&mut sim, "\"aP").unwrap();

            assert_eq!(sim.doc.to_string(), "hello helloworld");
        }

        /// Named-register round-trip for `R` (replace selection with
        /// register content), not just `y`/`p`.
        #[test]
        fn register_replace_with_explicit_named_register() {
            let mut sim: HelixSimulator<NormalMode> =
                HelixSimulator::new("hello world".to_string());
            sim.selection = helix_core::Selection::single(0, 5); // "hello"
            execute_normal_mode_command_internal(&mut sim, "\"ay").unwrap(); // register a = "hello"

            sim.selection = helix_core::Selection::single(6, 11); // "world"
            execute_normal_mode_command_internal(&mut sim, "\"aR").unwrap();

            assert_eq!(sim.doc.to_string(), "hello hello");
        }

        #[test]
        fn register_dispatch_handles_non_ascii_register_without_panicking() {
            // Regression: byte-length gating on a char index used to panic
            // for a multi-byte register char (e.g. "é" is 1 char, 2 bytes).
            // A well-formed 3-char command (quote + register + op) with a
            // non-ASCII register succeeds like any other register letter.
            let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello".to_string());
            assert!(execute_normal_mode_command_internal(&mut sim, "\"éy").is_ok());

            // An unsupported op with the same non-ASCII register is a clean
            // error, not a panic.
            let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello".to_string());
            assert_matches!(
                execute_normal_mode_command_internal(&mut sim, "\"éz"),
                Err(SimulatorError::UnknownRegisterOp { op: 'z' })
            );
        }

        #[test]
        fn non_ascii_arguments_are_accepted_by_argument_taking_commands() {
            let run = |text: &str, cmd: &str| -> HelixSimulator<NormalMode> {
                let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new(text.to_string());
                execute_normal_mode_command_internal(&mut sim, cmd).unwrap();
                sim
            };

            assert_eq!(run("a caf\u{e9} b", "f\u{e9}").selection.primary().head, 6);
            assert_eq!(run("abc", "r\u{1f600}").doc.to_string(), "\u{1f600}bc");
            assert_eq!(run("abc", "ms\u{e9}").doc.to_string(), "\u{e9}a\u{e9}bc");
            for cmd in ["mi\u{e9}", "ma\u{1f600}"] {
                run("abc", cmd);
            }
            for cmd in ["md\u{e9}", "mr\u{e9}\u{1f600}"] {
                let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("abc".to_string());
                assert_matches!(
                    execute_normal_mode_command_internal(&mut sim, cmd),
                    Err(SimulatorError::SurroundPairNotFound),
                    "{cmd:?}"
                );
            }
        }

        #[test]
        fn bare_non_ascii_character_is_an_unknown_command_not_a_panic() {
            let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("abc".to_string());
            assert!(execute_normal_mode_command_internal(&mut sim, "\u{e9}").is_err());
            assert!(execute_normal_mode_command_internal(&mut sim, "\u{1f600}").is_err());
        }

        #[test]
        fn register_dispatch_does_not_panic_on_malformed_length() {
            let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello".to_string());
            // Too short: just the prefix, no register/op.
            assert!(execute_normal_mode_command_internal(&mut sim, "\"").is_err());
            // Too short: prefix + register, missing op - also a multi-byte
            // register char (2 chars, 3 bytes), the original panic trigger.
            assert!(execute_normal_mode_command_internal(&mut sim, "\"é").is_err());
            // Too long: register + op + trailing char.
            assert!(execute_normal_mode_command_internal(&mut sim, "\"aay").is_err());
        }
    }

    // Regex-selection ("s <pattern>" / "S <pattern>") dispatch tests
    mod regex_selection_dispatch_tests {
        use super::*;
        use crate::helix::simulator::{HelixSimulator, NormalMode};
        use helix_core::Selection;

        #[test]
        fn dispatches_select_regex() {
            let mut sim: HelixSimulator<NormalMode> =
                HelixSimulator::new("foo bar foo".to_string());
            sim.selection = Selection::single(0, 11);

            execute_normal_mode_command_internal(&mut sim, "s foo").unwrap();

            assert_eq!(sim.selection.len(), 2);
        }

        #[test]
        fn dispatches_split_selection() {
            let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("a,b,c".to_string());
            sim.selection = Selection::single(0, 5);

            execute_normal_mode_command_internal(&mut sim, "S ,").unwrap();

            assert_eq!(sim.selection.len(), 3);
        }

        /// Pattern containing a literal space must survive intact - this is
        /// exactly why dispatch splits only the leading space rather than
        /// using `split(' ')` or `split_whitespace()`.
        #[test]
        fn pattern_with_space_is_preserved() {
            let mut sim: HelixSimulator<NormalMode> =
                HelixSimulator::new("foo bar foo bar".to_string());
            sim.selection = Selection::single(0, 15);

            execute_normal_mode_command_internal(&mut sim, "s foo bar").unwrap();

            assert_eq!(sim.selection.len(), 2);
        }

        #[test]
        fn invalid_regex_returns_err_not_panic() {
            let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello".to_string());
            sim.selection = Selection::single(0, 5);

            assert_matches!(
                execute_normal_mode_command_internal(&mut sim, "s ("),
                Err(SimulatorError::InvalidRegex(_))
            );
        }

        /// A bare "s"/"S" (no trailing space - never emitted by
        /// `RegexPromptPending`, which cancels on an empty buffer) falls
        /// through to the registry, which no longer has these registered
        /// (see `registry/definitions/selection.rs`), so it errors instead
        /// of silently no-op'ing like the old stub.
        #[test]
        fn bare_s_without_pattern_is_unknown_command() {
            let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello".to_string());
            assert!(execute_normal_mode_command_internal(&mut sim, "s").is_err());
            assert!(execute_normal_mode_command_internal(&mut sim, "S").is_err());
        }
    }
}
