//! Holdout for the P3-P4 batch, editor behaviour. Expected buffers follow hx 25.07.1.

#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;
#[path = "p34/keys.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod keys;

use common::content;
use keys::{assert_keys, editor, press};

macro_rules! hx_case {
    ($name:ident, $setup:expr, $keys:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_keys($setup, $keys, $expected);
        }
    };
}

hx_case!(test_779_s_match_inside_crlf, "a\r\n", "%sx*<Enter>r@", "@@");
hx_case!(
    test_779_split_keeps_graphemes_whole,
    "e\u{301}\n",
    "%Sx*<Enter>r@",
    "@@"
);
hx_case!(
    test_763_paste_after_unterminated_line,
    "ab\ncd",
    "xyjp",
    "ab\ncdab\n"
);
hx_case!(
    test_718_inside_nearest_plain_pair,
    "x **bold** y\n",
    "fomi*d",
    "x **** y\n"
);
hx_case!(
    test_720_goto_last_modification_after_undo,
    "abc\ndef\n",
    "iA<Esc>jiB<Esc>uggg.iZ<Esc>",
    "AZabc\ndef\n"
);
hx_case!(
    test_720_goto_last_modification_extends_in_select,
    "abc\ndef\n",
    "jiXY<Esc>ggvg.d",
    "ef\n"
);
hx_case!(
    test_674_yanked_text_is_searched,
    "foo x foo\n",
    "e\"/ynd",
    "foo x \n"
);
hx_case!(
    test_764_key_after_missing_pair_is_a_new_command,
    "abc\n",
    "mr([d",
    "abc\n"
);

#[test]
fn test_672_named_replay_beyond_the_budget_is_refused() {
    let mut state = editor("fn\n", None);
    press(&mut state, "ix<Esc>\"aQ999.Q");
    let before = content(&state);

    press(&mut state, "\"a11q");

    assert!(
        content(&state) == before,
        "replay changed {} chars to {}",
        before.len(),
        content(&state).len()
    );
    assert!(!state.ui.notifications.is_empty(), "no visible message");
}
