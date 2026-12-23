//! Match mode on several ranges (#757) and counted `c` (#762): the failures
//! and state the golden table cannot express.

use crate::grammar::commands::*;
use crate::helix::normal_command::NormalCommand;
use crate::helix::simulator::commands::movement;
use crate::helix::simulator::{
    AnyModeSimulator, HelixSimulator, InsertEntryCommand, NormalMode, SimulatorError,
};
use crate::helix::{Language, Register};
use crate::ids::CommandId;
use helix_core::{Range, Selection};
use std::assert_matches;
use std::num::NonZeroUsize;

type Motion = fn(&mut HelixSimulator, usize) -> Result<(), SimulatorError>;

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
    assert_matches!(error, SimulatorError::TooManyCursors { .. });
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
        assert_matches!(error, SimulatorError::TooManyCursors { .. });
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
    assert_matches!(error, SimulatorError::DocumentTooLarge { .. });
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
/// (#772).
#[test]
fn surround_edit_from_comment_whitespace_needs_a_pair_around_the_comment() {
    let text = "fn f() {\n    // (ab cd) ef\n}\n";
    let mut sim = prepared(text, &["j", "fb", ";"]);
    let error = sim.execute_command("mdm").unwrap_err();
    assert_eq!(error, SimulatorError::SurroundPairNotFound);
    assert_eq!(sim.display().content(), text);
}

/// A Rust `//` comment leads on to the code around it past the pair ending it
/// (#777). The expected texts are what `hx` 25.07.1 saves.
#[test]
fn closest_pair_of_a_line_comment_continues_into_the_code() {
    let body = |comment: &str| format!("fn f() {{\n    // {comment}\n}}\n");
    let code_gone = |comment: &str| format!("fn f() \n    // {comment}\n\n");
    let into_comment: &[&str] = &["gg", "j", "fa"];
    let on_a: &[&str] = &["j", "fa", ";"];
    let on_o: &[&str] = &["j", "fo", ";"];
    for (comment, setup, command) in [
        // A selection running from code into the comment.
        ("(a b)", into_comment, "mdm"),
        // The comment's own pair does not enclose the range.
        ("(a b) (c)", on_a, "mdm"),
        ("(c) a", on_a, "mdm"),
        // The count exceeds what the comment offers.
        ("((ab cd))", on_a, "3mdm"),
        ("((ab cd))", &["j", "fb", ";"], "2mdm"),
        // A word before the pair ending the comment.
        ("foo(x)", on_o, "mdm"),
    ] {
        let mut sim = prepared(&body(comment), setup);
        sim.execute_command(command).unwrap();
        let content = sim.display().content();
        assert_eq!(content, code_gone(comment), "`{command}` on {comment:?}");
    }
}

/// Without a pair that ends the comment, or in Python, the code is out of reach.
#[test]
fn closest_pair_of_a_comment_stops_where_hx_stops() {
    for (comment, keys, command) in [
        ("(a) b", ["j", "fa", ";"], "2mdm"),
        ("x (a) (c)", ["j", "fa", ";"], "2mdm"),
        ("foo(x) y", ["j", "fo", ";"], "mdm"),
    ] {
        let text = format!("fn f() {{\n    // {comment}\n}}\n");
        let mut sim = prepared(&text, &keys);
        let error = sim.execute_command(command).unwrap_err();
        assert_eq!(error, SimulatorError::SurroundPairNotFound, "{comment:?}");
    }

    let python = "x = (\n    # (a) (c)\n)\n";
    let mut sim = AnyModeSimulator::new(python.to_string()).with_language(Language::Py);
    for key in ["j", "fa", ";"] {
        sim.execute_command(key).unwrap();
    }
    sim.execute_command("2mdm").unwrap_err();
    assert_eq!(sim.display().content(), python);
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

/// What `command` leaves after `keys`, or `None` when it finds no pair
fn pair_edit(language: Language, text: &str, keys: &[&str], command: &str) -> Option<String> {
    let mut sim = AnyModeSimulator::new(text.to_string()).with_language(language);
    for key in keys {
        sim.execute_command(key).unwrap();
    }
    sim.execute_command(command).ok()?;
    Some(sim.display().content())
}

/// The paragraph rule of #782, recorded from `hx` 25.07.1
#[test]
fn doc_comments_and_markdown_pair_the_ends_of_a_block() {
    for (language, text, keys, command, expected) in [
        (
            Language::Rs,
            "/// (ab\n/// cd)\nfn f() {}\n",
            &["fb", ";"][..],
            "mdm",
            Some("/// ab\n/// cd\nfn f() {}\n"),
        ),
        (
            Language::Rs,
            "/// (ab\n///\n/// cd)\nfn f() {}\n",
            &["fb", ";"],
            "mdm",
            None,
        ),
        (
            Language::Rs,
            "/// (ab cd) (e)\nfn f() {}\n",
            &["fb", ";"],
            "mdm",
            None,
        ),
        (
            Language::Rs,
            "/// see (ab)\nfn f() {}\n",
            &["f)", ";"],
            "mdm",
            None,
        ),
        (
            Language::Md,
            "- [ ] (ab cd)\n",
            &["fb", ";"],
            "mdm",
            Some("- [ ] ab cd\n"),
        ),
        (Language::Md, "- a (x\n- y) b\n", &["fx", ";"], "mdm", None),
        (Language::Md, "(ab) cd.\n", &["fa", ";"], "mdm", None),
        (
            Language::Md,
            "a `x y` b\n",
            &["fx", ";"],
            "mdm",
            Some("a x y b\n"),
        ),
        (
            Language::Md,
            "x [ab cd] y\n",
            &["fc", ";"],
            "mdm",
            Some("x ab cd y\n"),
        ),
        (Language::Md, "(ab) [cd]\n", &["fa", ";"], "mdm", None),
        (Language::Md, "[(ab) cd]\n", &["fc", ";"], "mdm", None),
        (
            Language::Md,
            "[x](yz)\n",
            &["fy", ";"],
            "mdm",
            Some("[x]yz\n"),
        ),
        (Language::Md, "(bb) a\n", &[], "2mdm", Some("bb a\n")),
        (Language::Md, "((ab))\n", &["fa", ";"], "2mdm", None),
    ] {
        let edited = pair_edit(language, text, keys, command);
        assert_eq!(edited.as_deref(), expected, "`{command}` on {text:?}");
    }
}

/// `mm` marks where it lands with a change of the character there.
#[test]
fn match_in_markdown_follows_the_siblings_of_the_cursor() {
    for (language, text, keys, expected) in [
        (
            Language::Rs,
            "/// see x (ab cd)\nfn f() {}\n",
            &["fx", "l"][..],
            "/// see x (ab cd@\nfn f() {}\n",
        ),
        (Language::Md, ". [a] (b)\n", &[], ". [a] (b@\n"),
        (Language::Md, "x (a . (b) c)\n", &["f."], "x (a . (b@ c)\n"),
        (Language::Md, "a `b`\n", &[], "@ `b`\n"),
    ] {
        let mut sim = AnyModeSimulator::new(text.to_string()).with_language(language);
        for key in keys.iter().copied().chain(["mm", "c", "@", CMD_ESCAPE]) {
            sim.execute_command(key).unwrap();
        }
        assert_eq!(sim.display().content(), expected, "`mm` on {text:?}");
    }
}

/// Fenced code, recorded from `hx` 25.07.1
#[test]
fn match_in_fenced_code_pairs_what_hx_pairs() {
    let rust = "/// ```\n/// struct S<'a>;\n/// let c = 'x';\n/// ```\nfn f() {}\n";
    let string = "/// ```\n/// let s = \"a\n/// b\";\n/// ```\nfn f() {}\n";
    let plain = "```\nstruct S<'a>;\nlet c = 'x';\n```\n";
    for (language, text, keys, expected) in [
        // Neither a lifetime nor a char literal is a quote pair in Rust.
        (
            Language::Rs,
            rust,
            &["j", "j", "gh", "12l"][..],
            rust.replacen("'x", "@x", 1),
        ),
        (
            Language::Rs,
            rust,
            &["j", "j", "gh", "13l"],
            rust.replacen("x'", "@'", 1),
        ),
        (
            Language::Rs,
            string,
            &["j", "gh", "12l"],
            string.replacen("b\"", "b@", 1),
        ),
        // Without a grammar `hx` takes the quote before, on any line.
        (
            Language::Md,
            plain,
            &["j", "j", "gh", "8l"],
            plain.replacen('\'', "@", 1),
        ),
        // A fence pairs with nothing.
        (
            Language::Md,
            "```\nab\n```\n",
            &["j"],
            "```\n@b\n```\n".into(),
        ),
        (Language::Md, "```\nab\n```\n", &[], "@``\nab\n```\n".into()),
    ] {
        let mut sim = AnyModeSimulator::new(text.to_string()).with_language(language);
        for key in keys.iter().copied().chain(["mm", "c", "@", CMD_ESCAPE]) {
            sim.execute_command(key).unwrap();
        }
        assert_eq!(
            sim.display().content(),
            expected,
            "`mm` on {text:?} {keys:?}"
        );
    }

    let tildes = "/// ~~~\n/// (b c) [d] y\n/// ~~~\nfn f() {}\n";
    let edited = pair_edit(Language::Rs, tildes, &["j", "gh", "5l"], "mdm");
    assert_eq!(edited, Some(tildes.replacen("(b c)", "b c", 1)));
    // Backticks do not close a fence of tildes, so the text after it is prose.
    let mixed = "/// ~~~\n/// ```\n/// ~~~\n///\n/// (b c) [d] y\nfn f() {}\n";
    let keys = ["j", "j", "j", "j", "gh", "5l"];
    assert_eq!(pair_edit(Language::Rs, mixed, &keys, "mdm"), None);
    // `hx` reads all doc comments as one text, so an open fence reaches the next.
    let open = "fn f() {}\n/// ```\n/// a\nfn a() {}\n/// (b c) [d] y\nfn b() {}\n";
    let edited = pair_edit(Language::Rs, open, &keys, "mdm");
    assert_eq!(edited, Some(open.replacen("(b c)", "b c", 1)));
}

#[test]
fn point_cursor_a_word_motion_does_not_move_stays_a_point() {
    for (name, motion) in [
        ("w", movement::move_next_word_start as Motion),
        ("e", movement::move_next_word_end),
        ("W", movement::move_next_long_word_start),
        ("E", movement::move_next_long_word_end),
    ] {
        let mut sim = HelixSimulator::<NormalMode>::new("ab".to_string());
        sim.selection = Selection::point(2);
        motion(&mut sim, 1).unwrap();
        assert_eq!(sim.selection, Selection::point(2), "`{name}`");
    }
}

#[test]
fn recorded_counted_change_replays_its_count() {
    let sim = prepared(
        "a\nb\n",
        &[
            "Q", "x", "2c", "@", CMD_ESCAPE, "Q", ",", "ge", "q", CMD_ESCAPE,
        ],
    );
    assert_eq!(sim.display().content(), "@\n@\n@\n@\n");
}

#[test]
fn count_is_no_insert_entry_for_commands_that_take_none() {
    for command in ["3i", "2a", "2I", "2A"] {
        assert_eq!(InsertEntryCommand::parse(command), None, "`{command}`");
    }
}

/// Card ids and the quest form keep the pair a surround or object command names.
#[test]
fn match_command_ids_keep_the_argument() {
    for (typed, id) in [
        ("md(", "md("),
        ("2mr([", "mr(["),
        ("ms{", "ms{"),
        ("3mi(", "mi("),
        ("ma|", "ma|"),
    ] {
        let command = NormalCommand::parse(typed).unwrap();
        let card = command.command_id().map(CommandId::into_string);
        assert_eq!(card.as_deref(), Some(id), "`{typed}`");
        let used = command.uncounted().normalized().unwrap();
        assert_eq!(used.as_str(), id, "`{typed}`");
    }
}

/// A walk that rescans the pairs at every sibling takes minutes on these runs.
#[test]
fn closest_pair_walks_a_long_run_of_siblings_in_linear_time() {
    let pairs = "()".repeat(50_000);
    let words = "x()".repeat(50_000);
    let started = std::time::Instant::now();
    for (language, text, keys, left) in [
        (Language::Md, format!("(.{pairs})\n"), "l", "()\n"),
        (
            Language::Rs,
            format!("/// (.{pairs})\n"),
            "lllll",
            "/// ()\n",
        ),
        // Past the comment, `hx` reaches the braces around it.
        (
            Language::Rs,
            format!("{{\n// .{words}\n}}\n"),
            "jlll",
            "{}\n",
        ),
    ] {
        let mut sim = AnyModeSimulator::new(text).with_language(language);
        for key in keys.chars() {
            sim.execute_command(&key.to_string()).unwrap();
        }
        sim.execute_command("mim").unwrap();
        sim.execute_command("d").unwrap();
        assert_eq!(sim.display().content(), left);
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(30));
}

/// Quotes on two lines of a fence, recorded from `hx` 25.07.1
#[test]
fn quotes_of_two_fenced_lines_pair_for_mm_only() {
    // A Markdown fence without a grammar.
    let apostrophe = "```\ndon't\nfoo 'x' y\n```\n";
    // On a quote there is no pair, so `d` takes the quote alone.
    for command in ["mim", "mam"] {
        let keys = ["j", "j", "gh", "4l", command];
        let edited = pair_edit(Language::Md, apostrophe, &keys, "d");
        assert_eq!(
            edited,
            Some(apostrophe.replacen("'x", "x", 1)),
            "`{command}`"
        );
    }
    for keys in [&["j", "j", "gh", "4l"][..], &["j", "gh", "3l"]] {
        assert_eq!(pair_edit(Language::Md, apostrophe, keys, "mdm"), None);
    }
    // Rust code, where a comment or a char literal opens no string.
    let comment = "/// ```\n/// // say \"\n/// let s = \"x\";\n/// ```\nfn f() {}\n";
    let literal = "/// ```\n/// let q = '\"';\n/// let s = \"x\";\n/// ```\nfn f() {}\n";
    for text in [comment, literal] {
        let edited = pair_edit(Language::Rs, text, &["j", "j", "gh", "12l"], "mdm");
        assert_eq!(edited, Some(text.replacen("\"x\"", "x", 1)), "{text:?}");
    }
    let ticks = "```\na ` b\nc `d` e\n```\n";
    for (text, keys, expected) in [
        (
            apostrophe,
            &["j", "j", "gh", "6l"][..],
            apostrophe.replacen("'x", "@x", 1),
        ),
        (
            apostrophe,
            &["j", "j", "gh", "4l"],
            apostrophe.replacen("n't", "n@t", 1),
        ),
        (
            ticks,
            &["j", "j", "gh", "4l"],
            ticks.replacen("`d", "@d", 1),
        ),
        // A quote alone on its line goes on to the next one.
        (
            "```\nS<'a>\nc = 'x'\n```\n",
            &["j", "gh", "2l"],
            "```\nS<'a>\nc = @x'\n```\n".into(),
        ),
    ] {
        let mut sim = AnyModeSimulator::new(text.to_string()).with_language(Language::Md);
        for key in keys.iter().copied().chain(["mm", "c", "@", CMD_ESCAPE]) {
            sim.execute_command(key).unwrap();
        }
        assert_eq!(
            sim.display().content(),
            expected,
            "`mm` on {text:?} {keys:?}"
        );
    }
}

/// Where the siblings of `mm` end, recorded from `hx` 25.07.1
#[test]
fn match_looks_for_siblings_in_its_paragraph_only() {
    let list = "One line.\n\n- see (b)\n";
    let heading = "# Title.\nsee \"b\" x\n";
    let doc = "/// a, b\n///\n/// (c) d\nfn f() {}\n";
    for (language, text, keys, expected) in [
        (
            Language::Md,
            "a, b\n\n(c) d\n",
            &["l"][..],
            "a b\n\n(c) d\n".to_string(),
        ),
        (Language::Md, list, &["8l"], list.replacen('.', "", 1)),
        (Language::Md, heading, &["7l"], heading.replacen('.', "", 1)),
        (Language::Rs, doc, &["5l"], doc.replacen(',', "", 1)),
        // Code alone does not part the paragraph of two doc comments.
        (
            Language::Rs,
            "/// Adds one.\nfn a() {}\n\n/// See (b).\nfn b() {}\n",
            &["12l"],
            "/// Adds one.\nfn b() {}\n".to_string(),
        ),
    ] {
        let keys: Vec<&str> = keys.iter().copied().chain(["v", "mm"]).collect();
        let edited = pair_edit(language, text, &keys, "d");
        assert_eq!(edited, Some(expected), "{text:?}");
    }
}

#[test]
fn backticks_in_the_info_string_open_no_fence() {
    for (language, mark, code) in [
        (Language::Md, "", ""),
        (Language::Rs, "/// ", "fn f() {}\n"),
    ] {
        let text = format!("{mark}```foo``` it's\n{mark}\n{mark}say 'x' y\n{code}");
        let column = format!("{}l", mark.len() + 4);
        let edited = pair_edit(language, &text, &["j", "j", &column, "mim"], "d");
        assert_eq!(edited, Some(text.replacen("'x'", "''", 1)), "`{mark}`");
    }
}

/// Markdown links, recorded from `hx` 25.07.1
#[test]
fn match_looks_inside_the_parentheses_of_a_markdown_link() {
    // Blanks without a title make the parentheses plain text, not a link.
    let spaced = "x [a (b) c](d (e) f)";
    let dotted = "x [a](d.(e).f)";
    let titled = "x [a](u \"t u\") y";
    let only_title = "x [a](\"a b\") y";
    let ends = "[a] x b]";
    for (line, keys, command, expected) in [
        (spaced, &["fe", ";", "mim"][..], "d", "x [a (b) c](d () f)"),
        (ends, &["fx", ";", "mim"], "d", "[a]  b]"),
        // A destination is not opaque, unlike a code span.
        (dotted, &["fe", ";", "mim"], "d", "x [a](d.().f)"),
        (dotted, &["fd", ";", "mim"], "d", "x [a]()"),
        (titled, &["fu", ";", "v", "mm"], "d", "x [a]( y"),
        (titled, &["ft", ";", "mim"], "d", "x [a](u \"\") y"),
        // Between the destination and the title `hx` finds no pair.
        (titled, &["fu", ";", "mim"], "d", "x [a]( \"t u\") y"),
        (only_title, &["fb", ";", "mim"], "d", "x [a](\"\") y"),
    ] {
        for (language, prefix, code) in [
            (Language::Md, "", ""),
            (Language::Rs, "/// ", "fn f() {}\n"),
        ] {
            let text = format!("{prefix}{line}\n{code}");
            let edited = pair_edit(language, &text, keys, command);
            let expected = format!("{prefix}{expected}\n{code}");
            assert_eq!(edited, Some(expected), "{text:?} {keys:?}");
        }
    }
    // What opens a line of a doc comment is no part of the destination.
    let wrapped = "/// [b] [a](b(a)\n/// ) y\nfn f() {}\n";
    let edited = pair_edit(Language::Rs, wrapped, &["2f(", ";", "mim"], "d");
    assert_eq!(edited, Some(wrapped.replacen("(a)", "()", 1)));
}

/// Recorded in `hx` 25.07.1, where both `mdm` find nothing
#[test]
fn closest_pair_delete_finds_nothing_like_hx() {
    for (language, text, keys) in [
        (
            Language::Rs,
            "/// ```\n/// (b c)\n/// ```\nfn a() {}\n",
            &["j", "f)", ";", "mdm"][..],
        ),
        (Language::Md, "[a b](a<a>aa) y\n", &["f<", ";", "l", "2mdm"]),
    ] {
        let mut sim = AnyModeSimulator::new(text.to_string()).with_language(language);
        let (delete, setup) = keys.split_last().unwrap();
        for key in setup {
            sim.execute_command(key).unwrap();
        }
        assert_matches!(
            sim.execute_command(delete),
            Err(SimulatorError::SurroundPairNotFound),
            "{text:?}"
        );
        assert_eq!(sim.display().content(), text);
    }
}
