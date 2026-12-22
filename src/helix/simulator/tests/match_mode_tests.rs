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

/// From whitespace in a plain comment only the pair ending its text counts
/// (#772). The simulator never falls back to the code around the comment, though
/// `hx` does for some counts: a residual difference.
#[test]
fn surround_edit_from_comment_whitespace_needs_a_pair_around_the_comment() {
    for (text, setup, command) in [
        ("fn f() {\n    // (ab cd) ef\n}\n", ["j", "fb", ";"], "mdm"),
        ("fn f() {\n    // ((ab cd))\n}\n", ["j", "fb", ";"], "2mdm"),
    ] {
        let mut sim = prepared(text, &setup);
        let error = sim.execute_command(command).unwrap_err();
        assert_eq!(error, SimulatorError::SurroundPairNotFound, "{text:?}");
        assert_eq!(sim.display().content(), text);
    }
}

/// `hx` 25.07.1 can hang on whitespace outside the pair of a block comment, so
/// there is no golden and the cursor stays.
#[test]
fn match_stays_before_the_pair_of_a_block_comment() {
    let text = "fn f() {\n    /* (a b) */\n}\n";
    let mut sim = prepared(text, &["j", "f(", ";", "h", "mm", "c", "@", CMD_ESCAPE]);
    assert_eq!(sim.display().content(), "fn f() {\n    /*@(a b) */\n}\n");
    sim = prepared(text, &["j", "fa", ";", "l", "mm", "c", "@", CMD_ESCAPE]);
    assert_eq!(sim.display().content(), "fn f() {\n    /* (a b@ */\n}\n");
}

/// The register forms of `p`, `P` and `R` repeat the text in one undo step (#770).
#[test]
fn counted_register_commands_insert_that_many_copies_at_once() {
    for (command, expected) in [
        ("3\"rp", "abbbbc\n"),
        ("3\"rP", "abbbbc\n"),
        ("3\"rR", "abbbc\n"),
    ] {
        let mut sim = prepared("abc\n", &["l", "\"ry", command]);
        assert_eq!(sim.display().content(), expected, "`{command}`");
        sim.execute_command(CMD_UNDO).unwrap();
        assert_eq!(sim.display().content(), "abc\n", "`{command}`");
    }
}

/// The pair ending a comment counts only when it encloses the range: here the
/// cursor is on whitespace left or right of it. `hx` can hang on such positions,
/// so there are no goldens.
#[test]
fn surround_edit_from_whitespace_beside_the_pair_ending_a_comment_finds_none() {
    for (text, setup) in [
        ("//    (ab cd)\n", ["f(", ";", "2h"]),
        ("// (ab cd)   \n", ["f)", ";", "l"]),
    ] {
        let mut sim = prepared(text, &setup);
        let error = sim.execute_command("mdm").unwrap_err();
        assert_eq!(error, SimulatorError::SurroundPairNotFound, "{text:?}");
        assert_eq!(sim.display().content(), text);
    }
}
