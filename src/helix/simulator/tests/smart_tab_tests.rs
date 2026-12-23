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

/// At depth 0 a first word that starts no item is a node of its own (#722).
#[test]
fn tab_in_the_first_word_stops_at_its_end_outside_brackets_and_items() {
    for (text, keys, expected) in [
        ("foo bar {\n}\n", &["a"][..], "foo@ bar {\n}\n"),
        ("    foo bar\n", &["fo", ";", "i"], "    foo@ bar\n"),
        ("fn f() {\n}\n", &["a"], "fn f() {\n}@\n"),
        // Behind the word the block is what follows.
        ("foo bar {}\n", &["e", "a"], "foo bar {}@\n"),
        (
            "{\n    foo bar\n}\n",
            &["j", "fo", ";", "i"],
            "{\n    foo bar\n}@\n",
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
