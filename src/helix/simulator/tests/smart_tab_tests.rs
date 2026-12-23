//! Insert-mode `Tab` after text on the line (#583). The cases recorded from
//! `hx` for `rs` live in the golden table; `py` and `md` have no bracket rule,
//! so `Tab` after text must leave the document and the selection as they are.

use super::{SCENARIO_14, probed_in};
use crate::grammar::commands::*;
use crate::helix::Language;
use crate::helix::simulator::AnyModeSimulator;

#[test]
fn tab_after_text_leaves_python_and_markdown_untouched() {
    for language in [Language::Py, Language::Md] {
        let without_tab = probed_in(SCENARIO_14, language, &[CMD_APPEND_LINE_END, CMD_ESCAPE]);
        let with_tab = probed_in(
            SCENARIO_14,
            language,
            &[CMD_APPEND_LINE_END, CMD_INSERT_TAB, CMD_ESCAPE],
        );
        assert_eq!(with_tab, without_tab, "{language:?}");
    }
}

/// A first word that starts no item is a node of its own (#722), also in a\n/// block opened on an earlier line.
#[test]
fn tab_in_the_first_word_stops_at_its_end() {
    for (text, keys, expected) in [
        ("foo bar {\n}\n", &["a"][..], "foo@ bar {\n}\n"),
        ("    foo bar\n", &["fo", ";", "i"], "    foo@ bar\n"),
        ("fn f() {\n}\n", &["a"], "fn f() {\n}@\n"),
        // Behind the word the block is what follows.
        ("foo bar {}\n", &["e", "a"], "foo bar {}@\n"),
        (
            "{\n    foo bar\n}\n",
            &["j", "fo", ";", "i"],
            "{\n    foo@ bar\n}\n",
        ),
    ] {
        let mut sim = AnyModeSimulator::new(text.to_string()).with_language(Language::Rs);
        for key in keys
            .iter()
            .copied()
            .chain([CMD_INSERT_TAB, "@", CMD_ESCAPE])
        {
            sim.execute_command(key).unwrap();
        }
        assert_eq!(sim.display().content(), expected, "{text:?} {keys:?}");
    }
}

/// Recorded in `hx` 25.07.1 (#794)
#[test]
fn tab_in_a_one_line_statement_goes_to_its_end() {
    for (text, column, expected) in [
        ("use a::b;\n", 1, "use a::b;@\n"),
        ("use a::b;\n", 4, "use a@::b;\n"),
        ("use a::b;\n", 5, "use a::b@;\n"),
        ("let sum = a + b;\n", 1, "let sum = a + b;@\n"),
        ("let sum = a + b;\n", 4, "let sum@ = a + b;\n"),
        ("let sum = a + b;\n", 9, "let sum = a + b;@\n"),
        ("let sum = a + b;\n", 10, "let sum = a@ + b;\n"),
        ("let sum = a + b;\n", 11, "let sum = a + b@;\n"),
        ("let sum = a + b;\n", 15, "let sum = a + b;@\n"),
        ("let x = \"a;b\";\n", 8, "let x = \"a;b\"@;\n"),
        ("let x: u8 = 1;\n", 9, "let x: u8 = 1;@\n"),
        ("x += 1; {}\n", 1, "x += 1@; {}\n"),
        ("x += 1; {}\n", 6, "x += 1;@ {}\n"),
        ("foo() {}\n", 3, "foo()@ {}\n"),
        ("foo bar(a) {}\n", 3, "foo bar(a)@ {}\n"),
        ("foo bar {}\n", 3, "foo bar {}@\n"),
        ("    return x;\n", 6, "    return x@;\n"),
        (
            "fn f() {\n    x = y + 1;\n}\n",
            5,
            "fn f() {\n    x = y + 1@;\n}\n",
        ),
        (
            "fn f() {\n    x += 1; y\n}\n",
            11,
            "fn f() {\n    x += 1; y\n}@\n",
        ),
        (
            "fn f() {\n    foo bar\n}\n",
            7,
            "fn f() {\n    foo bar\n}@\n",
        ),
    ] {
        let mut sim = AnyModeSimulator::new(text.to_string()).with_language(Language::Rs);
        let down = usize::from(text.starts_with("fn"));
        let keys = std::iter::repeat_n("j", down)
            .chain(std::iter::repeat_n("l", column))
            .chain(["i", CMD_INSERT_TAB, "@", CMD_ESCAPE]);
        for key in keys {
            sim.execute_command(key).unwrap();
        }
        assert_eq!(sim.display().content(), expected, "{text:?} {column}");
    }
}
