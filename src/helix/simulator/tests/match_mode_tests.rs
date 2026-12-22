//! Match mode on several ranges (#757) and counted `c` (#762): the failures
//! and state the golden table cannot express.

use crate::grammar::commands::*;
use crate::helix::simulator::{
    AnyModeSimulator, HelixSimulator, InsertEntryCommand, NormalMode, SimulatorError,
};
use crate::helix::{Language, Register};
use helix_core::{Range, Selection};
use std::num::NonZeroUsize;

fn prepared(text: &str, keys: &[&str]) -> AnyModeSimulator {
    let mut sim = AnyModeSimulator::new(text.to_string()).with_language(Language::Rs);
    for key in keys {
        sim.execute_command(key).unwrap();
    }
    sim
}

#[test]
fn surround_edit_on_several_ranges_is_all_or_nothing() {
    let overlap = SimulatorError::SurroundCursorOverlap;
    let missing = SimulatorError::SurroundPairNotFound;
    for (text, setup, command, expected) in [
        ("(a)\nb\n", ["l", "C"], "md(", &missing),
        ("(ab)\n", ["x", "s a|b"], "md(", &overlap),
        ("(ab)\n", ["x", "s a|b"], "mr([", &overlap),
        ("(a) b\n", ["x", "s a|b"], "mr([", &missing),
        ("(a) b\n", ["x", "s a|b"], "mdm", &missing),
    ] {
        let mut sim = prepared(text, &setup);
        let error = sim.execute_command(command).unwrap_err();
        assert_eq!(&error, expected, "`{command}` on {text:?}");
        assert_eq!(sim.display().content(), text, "`{command}` on {text:?}");
    }
}

#[test]
fn macro_carries_on_after_overlapping_surround_cursors() {
    let mut sim = prepared("(x)\n(ab)\n", &["Q", "md(", "d", "Q", "j", "x", "s a|b"]);
    sim.execute_command("q").unwrap();
    assert_eq!(sim.display().content(), "\n()\n");
}

#[test]
fn counted_change_without_yank_opens_that_many_lines() {
    let mut sim = prepared("a\nb\n", &["x", "2Alt-c", "@", CMD_ESCAPE]);
    assert_eq!(sim.display().content(), "@\n@\nb\n");
    sim.execute_command("u").unwrap();
    assert_eq!(sim.display().content(), "a\nb\n");
}

#[test]
fn counted_change_into_a_register_opens_that_many_lines() {
    let sim = prepared("a\nb\n", &["x", "2\"rc", "@", CMD_ESCAPE, "\"rp"]);
    assert_eq!(sim.display().content(), "@\na\n@\na\nb\n");
}

#[test]
fn counted_change_past_the_cursor_limit_changes_nothing() {
    let text = "a\nb\n".repeat(11);
    let mut sim = prepared(&text, &["%", "s a\\n"]);
    let error = sim.execute_command("999c").unwrap_err();
    assert!(matches!(error, SimulatorError::TooManyCursors { .. }));
    assert_eq!(sim.display().content(), text);
}

#[test]
fn refused_counted_change_writes_no_register_and_keeps_the_selection() {
    // Point cursors on empty lines that stay apart once their breaks are gone.
    let text = "\nx\n".repeat(11);
    let points: Vec<Range> = (0..11).map(|line| Range::point(line * 3)).collect();
    let register = Register::from('r');
    let count = NonZeroUsize::new(999).unwrap();
    for entry in [
        InsertEntryCommand::Change {
            register: Register::Unnamed,
            count,
        },
        InsertEntryCommand::Change { register, count },
        InsertEntryCommand::ChangeNoYank { count },
    ] {
        let mut sim = HelixSimulator::<NormalMode>::new(text.clone());
        sim.selection = Selection::new(points.clone().into(), 0);
        let failed = sim.begin_insert(entry).err().unwrap();
        let (sim, error) = *failed;
        assert!(matches!(error, SimulatorError::TooManyCursors { .. }));
        assert_eq!(sim.selection.ranges(), points, "{entry:?}");
        for target in [Register::Unnamed, register] {
            assert_eq!(sim.registers.get_values(target), None, "{entry:?}");
        }
        assert_eq!(sim.doc.to_string(), text, "{entry:?}");
    }
}

#[test]
fn counted_change_past_the_size_cap_changes_nothing() {
    let text = format!("{}x\ny\n", " ".repeat(2000));
    let mut sim = prepared(&text, &["j", "x"]);
    let error = sim.execute_command("999c").unwrap_err();
    assert!(matches!(error, SimulatorError::DocumentTooLarge { .. }));
    assert_eq!(sim.display().content(), text);
    sim.execute_command(CMD_UNDO).unwrap();
    assert_eq!(sim.display().content(), text, "no history entry was left");
}

/// The expected errors are where `hx` 25.07.1 leaves the text as it is.
#[test]
fn closest_pair_of_a_selection_ending_in_a_comment_is_not_the_code_around_it() {
    let line = "fn f() {\n    // a b\n    let y = 1;\n}";
    let block = "fn f() {\n    /* a b */\n    let y = 1;\n}\n";
    let into_comment: &[&str] = &["gg", "j", "fa"];
    let doc = "fn f() {\n    /// a b\n    fn g() {}\n}\n";
    for (text, setup) in [
        (doc, &["j", "gl"] as &[&str]),
        (line, into_comment),
        (line, &["gg", "j", "v", "fa"]),
        (line, &["j", "fa", ";", "v", "gg"]),
        (block, into_comment),
    ] {
        for command in ["mdm", "mrm("] {
            let mut sim = prepared(text, setup);
            let error = sim.execute_command(command).unwrap_err();
            assert_eq!(error, SimulatorError::SurroundPairNotFound, "{setup:?}");
            assert_eq!(sim.display().content(), text, "{setup:?} `{command}`");
        }
    }
}

/// `hx` 25.07.1 leaves the text as it is: only `mm` knows these pairs.
#[test]
fn closest_surround_knows_no_typographic_pair() {
    let text = "a «bc» d\n";
    for command in ["mdm", "mrm("] {
        let mut sim = AnyModeSimulator::new(text.to_string()).with_language(Language::Md);
        sim.execute_command("fb").unwrap();
        let error = sim.execute_command(command).unwrap_err();
        assert_eq!(error, SimulatorError::SurroundPairNotFound, "`{command}`");
        assert_eq!(sim.display().content(), text, "`{command}`");
    }
}
