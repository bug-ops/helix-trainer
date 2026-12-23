//! Key-level editor behaviour. Expected buffers were recorded from hx 25.07.1.
//! Covers #712, #714, #715, #716, #717, #673, #671 and #711.

use std::sync::Arc;
use std::time::Duration;

use crate::common::{bundled, content, is_completed, key, play, scenario, type_keys};
use crossterm::event::{KeyCode, KeyModifiers};
use helix_trainer::game::LiveScenario;
use helix_trainer::helix::Language;
use helix_trainer::ui::AppState;

/// A task whose target is never reached, so every key is applied.
fn editor(setup: &str, cursor: (usize, usize)) -> AppState {
    play(scenario(
        "accept_edit",
        setup,
        cursor,
        "unreachable target",
        (0, 0),
    ))
}

fn assert_keys(setup: &str, cursor: (usize, usize), keys: &str, expected: &str) {
    let mut state = editor(setup, cursor);
    type_keys(&mut state, keys);
    assert_eq!(content(&state), expected, "keys {keys:?} on {setup:?}");
}

macro_rules! hx_case {
    ($name:ident, $setup:expr, $cursor:expr, $keys:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_keys($setup, $cursor, $keys, $expected);
        }
    };
}

#[test]
fn test_712_extended_selection_does_not_complete_a_cursor_target() {
    let mut state = play(bundled("combined_move_004"));

    type_keys(&mut state, "xx");

    assert!(!is_completed(&state));
}

#[test]
fn test_712_selection_head_is_not_the_block_cursor() {
    let mut state = play(scenario("accept_w", "abc def", (0, 0), "abc def", (0, 4)));

    type_keys(&mut state, "w");

    assert!(!is_completed(&state), "block cursor is on column 3");
}

#[test]
fn test_712_point_cursor_does_not_complete_a_selection_scenario() {
    let mut state = play(bundled("find_prev_char_001"));

    type_keys(&mut state, "hhhh");

    assert!(!is_completed(&state));
}

hx_case!(
    test_714_gh_keeps_all_cursors,
    "  ab\n  cd",
    (0, 2),
    "Cghd",
    " ab\n cd"
);
hx_case!(
    test_714_gs_keeps_all_cursors,
    "  ab\n  cd",
    (0, 0),
    "Cgsd",
    "  b\n  d"
);
hx_case!(
    test_714_next_paragraph_keeps_all_cursors,
    "aa\nbb\n\ncc\ndd\n\nee",
    (0, 0),
    "C]pd",
    "cc\ndd\n\nee"
);

hx_case!(
    test_715_prev_paragraph_includes_the_cursor_character,
    "fn one() {}\n\nfn two() {}\n\nfn three() {}",
    (4, 6),
    "[pd",
    "fn one() {}\n\nfn two() {}\n\ne() {}"
);

hx_case!(
    test_716_count_replace_with_yanked,
    "ab cd",
    (0, 0),
    "ey2R",
    "abab cd"
);
#[test]
fn test_716_count_paste_is_one_undo_step() {
    let mut state = editor("ab cd", (0, 0));
    type_keys(&mut state, "ey2p");
    assert_eq!(content(&state), "ababab cd");

    type_keys(&mut state, "u");

    assert_eq!(content(&state), "ab cd");
}

hx_case!(test_716_count_switch_case, "ab cd", (0, 0), "2~", "Ab cd");
hx_case!(
    test_716_count_match_inner_word,
    "ab cd",
    (0, 0),
    "2miwd",
    " cd"
);
hx_case!(
    test_716_count_goto_line_end,
    "ab cd",
    (0, 0),
    "2gld",
    "ab c"
);
hx_case!(
    test_716_count_goto_first_nonwhitespace,
    "  ab",
    (0, 0),
    "2gsd",
    "  b"
);
hx_case!(
    test_716_count_next_paragraph,
    "a\n\nb\n\nc",
    (0, 0),
    "2]pd",
    "c"
);
hx_case!(
    test_716_count_macro_replay,
    "Z\n",
    (0, 0),
    "xyQpQ2q",
    "Z\nZ\nZ\nZ\n"
);

hx_case!(
    test_717_match_inside_closest_pair,
    "f(abcd)",
    (0, 0),
    "lllmimd",
    "f()"
);
hx_case!(
    test_717_match_around_closest_pair,
    "f(abcd)",
    (0, 0),
    "lllmamd",
    "f"
);

#[test]
fn test_673_dot_repeat_of_a_named_register_change_writes_the_default_register() {
    let mut state = editor("abc\n", (0, 0));

    type_keys(&mut state, "\"acZ");
    key(&mut state, KeyCode::Esc, KeyModifiers::NONE);
    type_keys(&mut state, "l.\"ap");

    assert_eq!(content(&state).trim_end(), "ZbZ\na");
}

#[test]
fn test_671_ctrl_c_uses_the_python_comment_token() {
    let mut python = scenario("accept_py", "a = 1", (0, 0), "unreachable target", (0, 0));
    python.setup.language = Some(Language::Py);
    let mut state = play(python);

    key(&mut state, KeyCode::Char('c'), KeyModifiers::CONTROL);

    assert_eq!(content(&state), "# a = 1");
}

const DOCUMENT_CAP: usize = 1_000_000;

#[test]
fn test_711_paste_that_would_exceed_the_document_cap_is_refused() {
    let line = format!("{}\n", "a".repeat(99_999));
    let mut state = editor(&line, (0, 0));

    for _ in 0..3 {
        type_keys(&mut state, "%yp");
    }
    let before = content(&state);
    assert_eq!(before.chars().count(), 800_000, "below the cap edits apply");
    type_keys(&mut state, "%yp");

    let after = content(&state);
    assert!(
        after.chars().count() <= DOCUMENT_CAP,
        "{}",
        after.chars().count()
    );
    assert!(
        after == before,
        "refused paste leaves the document unchanged"
    );
}

#[test]
fn replay_with_a_failing_step_is_one_action() {
    let task = scenario("accept_replay", "ab\ncd\n", (0, 0), "zz\nzd\n", (1, 0));
    let mut live = LiveScenario::new(Arc::new(task));
    for command in ["Q", "fb", "rz", "Q", "j", "gh"] {
        live.apply_text(command, Duration::ZERO).expect(command);
    }
    let before = live.action_count();

    live.apply_text("q", Duration::ZERO).expect("replay");

    assert_eq!(live.action_count(), before + 1);
    assert!(live.is_completed());
}
