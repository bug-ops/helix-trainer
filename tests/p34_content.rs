//! P3-P4 batch, comment pair lookup, smart tab, scenarios and CI wiring
//! (#722, #777, #782, #676, #646, #738, #727). Expected buffers were recorded from hx 25.07.1.

#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;
#[path = "p34/keys.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod keys;

use common::{bundled, is_completed, play};
use helix_trainer::config::ScenarioLoader;
use keys::{assert_rust_keys, press};

#[test]
fn test_722_tab_on_the_first_token_stays_on_the_line() {
    let body = " add(a: i32, b: i32) -> i32 {\n    let sum = a + b;\n    sum\n}\n";
    assert_rust_keys(
        &format!("Zfn{body}"),
        "a<Tab><Esc>i@<Esc>",
        &format!("Zfn@{body}"),
    );
}

#[test]
fn test_777_selection_from_code_into_comment_takes_the_code_pair() {
    assert_rust_keys(
        "fn f() {\n    // (a b)\n    let y = 1;\n}\n",
        "ggjfamimd",
        "fn f() {}\n",
    );
}

#[test]
fn test_782_comment_pair_not_around_the_cursor_continues_into_code() {
    assert_rust_keys("fn f() {\n    // (a b) (c)\n}\n", "jfa;mimd", "fn f() {}\n");
}

#[test]
fn test_782_doc_comment_takes_the_pair_of_the_paragraph_ends() {
    assert_rust_keys(
        "/// see (x (ab cd) y)\nfn f() {}\n",
        "fb;mimd",
        "/// see ()\nfn f() {}\n",
    );
}

#[test]
fn test_782_doc_comment_pair_spans_lines() {
    assert_rust_keys(
        "/// (ab\n/// cd)\nfn f() {}\n",
        "fb;mimd",
        "/// ()\nfn f() {}\n",
    );
}

#[test]
fn test_676_plain_search_does_not_complete_the_scenario() {
    let mut state = play(bundled("search_selection_001"));

    press(&mut state, "/count<Enter>");

    assert!(!is_completed(&state));
}

#[test]
fn test_646_line_scroll_commands_are_taught_on_long_documents() {
    let scenarios = ScenarioLoader::new()
        .load_from_embedded("en")
        .expect("bundled scenarios load");

    for command in ["zj", "zk"] {
        assert!(
            scenarios.iter().any(|s| {
                s.setup.file_content.lines().count() >= 60
                    && s.metadata
                        .commands_taught
                        .iter()
                        .any(|taught| taught.as_str() == command)
            }),
            "no long scenario teaches {command}"
        );
    }
}

#[test]
fn test_738_miri_failures_are_not_hidden() {
    let workflow = include_str!("../.github/workflows/miri.yml");

    assert!(!workflow.contains("continue-on-error"));
    assert!(workflow.contains("issues: write"));
    assert!(workflow.contains("cancelled"));
}

#[test]
fn test_727_app_keys_fuzz_target_is_wired_in() {
    assert!(include_str!("../fuzz/Cargo.toml").contains("app_keys"));
    assert!(include_str!("../.github/workflows/fuzz.yml").contains("app_keys"));
}
