//! Holdout for the P3-P4 batch, comment pair lookup (#782). Recorded from hx 25.07.1.

#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;
#[path = "p34/keys.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod keys;

use keys::assert_rust_keys;

#[test]
fn test_782_count_beyond_the_comment_pairs_continues_into_code() {
    assert_rust_keys(
        "fn f() {\n    // ((ab cd))\n}\n",
        "jfb;2mimd",
        "fn f() {}\n",
    );
}

#[test]
fn test_782_doc_comment_without_an_end_pair_at_the_cursor() {
    assert_rust_keys(
        "/// (ab cd) (e)\nfn f() {}\n",
        "fb;mimd",
        "/// (a cd) (e)\nfn f() {}\n",
    );
}

#[test]
fn test_782_doc_comment_punctuation_keeps_sibling_matching() {
    assert_rust_keys(
        "/// see (ab)\nfn f() {}\n",
        "f);mimd",
        "/// see (ab\nfn f() {}\n",
    );
}

#[test]
fn test_782_doc_comment_match_bracket_from_a_blank() {
    assert_rust_keys(
        "/// see x (ab cd)\nfn f() {}\n",
        "fx;lmmd",
        "/// see x (ab cd\nfn f() {}\n",
    );
}
