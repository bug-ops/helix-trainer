//! Holdout, P2-P4 batch, editor behaviour. Expected buffers come from hx 25.07.1.

#[path = "b788/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod b788;
#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;

use b788::assert_keys_in;
use helix_trainer::helix::Language;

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

hx_cases! { None;
    test_789_append_at_a_later_grapheme: "ae\u{301}\n", "laZ<Esc>" => "ae\u{301}Z\n";
    test_791_shrink_of_linewise_range: "one\ntwo\nthree\n", "vjj<A-x>d" => "three\n";
    test_793_open_above_after_emptying: "ab\r\ncd\r\n", "%dOz<Esc>" => "z\r\n";
    test_l4_till_enter_backwards: "abcd\nef\ngh\n", "jlT<Enter>d" => "abcd\n\ngh\n";
    test_l4_find_enter_on_crlf: "ab\r\ncd\r\n", "f<Enter>d" => "cd\r\n";
    test_797_named_key_cancels_find: "abc\n", "f<BS>d" => "bc\n";
    test_796_altgr_text_object_argument: "[ab] c\n", "lmi<G-[>d" => "[] c\n";
}

hx_cases! { Some(Language::Rs);
    test_792_case_13_string_masked_in_markdown_rust_fence:
        "fn f() {}\n/// ```rs\n/// f(a \")\" b)\n/// ```\nfn g() {}\n", "jjf(mmd"
        => "fn f() {}\n/// ```rs\n/// f(a \")\" b\n/// ```\nfn g() {}\n";
    test_794_method_without_call: "a.b {}\n", "li<Tab>@<Esc>" => "a.b@ {}\n";
    test_794_call_with_argument: "foo bar(a) {}\n", "llli<Tab>@<Esc>" => "foo bar(a)@ {}\n";
}

hx_cases! { Some(Language::Md);
    test_792_case_5_fence_with_unknown_language:
        "```zzz\n(b c) [d] y\n```\n", "jlmdm" => "```zzz\n(b c) [d] y\n```\n";
    test_792_case_12_other_pair_of_touching_quotes: "\"b\"\"b\"\n", "llmimd" => "\"\"\"b\"\n";
}
