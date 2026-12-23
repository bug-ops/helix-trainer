//! P2-P4 batch, editor behaviour (#788-#794, #796, #797). Expected buffers come from hx 25.07.1.

#[path = "b788/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod b788;
#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;

use b788::{assert_keys_in, editor, press};
use common::scenario;
use helix_trainer::game::{GameSession, PlayableScenario, SessionAfterAction};
use helix_trainer::helix::{Language, Pos};

macro_rules! hx_cases {
    ($lang:expr; $($name:ident: $setup:expr, $keys:expr => $expected:expr;)+) => {
        $(
            #[test]
            fn $name() {
                assert_keys_in($lang, $setup, $keys, $expected);
            }
        )+
    };
}

#[test]
fn test_789_keep_matches_the_point_cursor() {
    let mut state = editor("abc\n", None);

    press(&mut state, "Ka<Enter>");

    let messages: Vec<String> = state
        .ui
        .notifications
        .visible()
        .map(helix_trainer::ui::Notification::message)
        .collect();
    assert!(messages.is_empty(), "{messages:?}");
}

#[test]
fn test_788_scenario_cursor_below_the_first_screen_is_in_view() {
    let text = b788::numbered(60);
    let task = scenario("accept_788", &text, (40, 5), "unreachable", (0, 0));
    let session = GameSession::new(task).expect("session starts");

    let SessionAfterAction::StillActive(session) = session.record_action("zk").expect("zk runs")
    else {
        panic!("unreachable target reached");
    };

    assert_eq!(
        session.current_cursor(),
        Pos::try_from([39, 0]).expect("in range")
    );
}

hx_cases! { None;
    test_789_append_keeps_the_grapheme_whole: "e\u{301}x\n", "aZ<Esc>" => "e\u{301}Zx\n";
    test_789_switch_case_takes_the_point_cursor: "ABC\n", "`" => "aBC\n";
    test_789_to_uppercase_takes_the_point_cursor: "abc\n", "<A-`>" => "Abc\n";
    test_790_converging_goto_extends_every_range: "ab\ncd\nef\n", "Cvged" => "f\n";
    test_791_shrink_keeps_every_one_line_range:
        "let sum = item + item + item;\n", "%sitem<Enter><A-x>d" => "let sum =  +  + ;\n";
    test_791_shrink_drops_partial_first_and_last_lines:
        "abc\ndef\nghi\n", "lvjj<A-x>d" => "abc\nghi\n";
    test_793_emptied_crlf_document_keeps_crlf: "a\r\n", "xdob<Esc>" => "\r\nb";
    test_793_enter_after_emptying_keeps_crlf: "a\r\n", "xdib<Enter>c<Esc>" => "b\r\nc";
    test_l4_find_enter_reaches_the_line_ending: "abcd\nef\ngh\n", "f<Enter>d" => "ef\ngh\n";
    test_l4_till_enter_stops_before_it: "abcd\nef\ngh\n", "t<Enter>d" => "\nef\ngh\n";
    test_l4_counted_find_enter: "abcd\nef\ngh\n", "2f<Enter>d" => "gh\n";
    test_l4_find_enter_backwards: "abcd\nef\ngh\n", "jlF<Enter>d" => "abcd\ngh\n";
    test_l4_find_tab: "ab\tcd\nef\n", "f<Tab>d" => "cd\nef\n";
    test_l4_repeat_keeps_the_target_before_enter: "abcxc\nefc\n", "fcf<Enter><A-.>d" => "abcxc\n";
    test_797_replace_with_tab: "fn\n", "r<Tab>" => "\tn\n";
    test_797_alt_chord_is_the_find_argument: "aqbc\n", "f<A-q>d" => "bc\n";
    test_797_ctrl_chord_is_the_replace_argument: "fn\n", "r<C-a>" => "an\n";
    test_796_altgr_find_argument: "a{b\n", "f<G-{>d" => "b\n";
    test_796_altgr_replace_argument: "ab\n", "r<G-{>" => "{b\n";
    test_796_altgr_surround_argument: "ab\n", "ms<G-[>" => "[a]b\n";
    test_796_altgr_prompt_text: "a{b\n", "%s[<G-{>]<Enter>rz" => "azb\n";
}

hx_cases! { Some(Language::Py);
    test_792_case_1_match_from_comment_text_goes_to_the_next_closer: "# (a) x (b)\n", "fxmmd" => "# (a) x (b\n";
}

hx_cases! { Some(Language::Rs);
    test_792_case_4_rust_comment:
        "fn f() {\n    // (a) x (b)\n}\n", "jfxmmd" => "fn f() {\n    // (a) x (b\n}\n";
    test_792_case_2_quote_in_block_comment: "/* it's\n 'b' */\n", "fsF'mmd" => "/* it's\n b' */\n";
    test_792_case_10_attribute_free_angle_is_not_a_tag:
        "/// x, <b y> (d)\nfn f() {}\n", "f,;mmd" => "/// x, <b y (d)\nfn f() {}\n";
    test_792_case_13_string_masked_in_doc_fence:
        "/// ```edition2021\n/// f(a \")\" b)\n/// ```\nfn g() {}\n", "jf(mmd"
        => "/// ```edition2021\n/// f(a \")\" b\n/// ```\nfn g() {}\n";
    test_794_use_path_goes_after_the_semicolon: "use a::b;\n", "llli<Tab>@<Esc>" => "use a::b;@\n";
    test_794_before_the_right_hand_side:
        "let sum = a + b;\n", "llllllllli<Tab>@<Esc>" => "let sum = a + b;@\n";
    test_794_inside_the_right_hand_side:
        "let sum = a + b;\n", "llllllllllli<Tab>@<Esc>" => "let sum = a + b@;\n";
    test_794_bare_words_go_to_the_line_end: "foo bar\n", "ea<Tab>@<Esc>" => "foo bar@\n";
    test_794_call_stops_before_the_block: "foo() {}\n", "llli<Tab>@<Esc>" => "foo()@ {}\n";
    test_794_statement_stops_before_semicolon: "x += 1; {}\n", "li<Tab>@<Esc>" => "x += 1@; {}\n";
}

hx_cases! { Some(Language::Md);
    test_792_case_5_fence_without_language:
        "```\n(b c) [d] y\n```\n", "jlmdm" => "```\n(b c) [d] y\n```\n";
    test_792_case_11_quote_matches_the_nearest_earlier_one:
        "\"b\";;\n\"b\";\n\"b\".\n", "jvmmd" => "\"bb\";\n\"b\".\n";
    test_792_case_14_brackets_in_a_link_destination:
        "x [a](u.[v].w) q\n", "f.l;mimd" => "x [a]() q\n";
}
