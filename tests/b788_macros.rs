//! P2-P4 batch, key-level macros (#795). Expected buffers come from hx 25.07.1.

#[path = "b788/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod b788;
#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;

use b788::{assert_keys, completed, press};
use common::{app, clock, scenario, start_first};
use helix_trainer::gamification::UserProfile;

#[test]
fn test_795_yanked_key_text_runs_as_a_macro() {
    assert_keys("xd\nabc\ndef\n", "vl\"ayjgh\"aq", "xd\ndef\n");
}

#[test]
fn test_795_yanked_bracketed_key_names_are_parsed() {
    assert_keys(
        "i-<gt><space><esc>\nzz\n",
        "x_\"ayjgh\"aq",
        "i-<gt><space><esc>\n-> zz\n",
    );
}

#[test]
fn test_795_recorded_macro_pastes_as_key_text() {
    assert_keys(
        "abc\n",
        "Qi-> <Esc>Q\"@p",
        "-> ai<minus><gt><space><esc>bc\n",
    );
}

#[test]
fn test_795_replay_of_a_missing_surround_pair_consumes_keys_as_hx_does() {
    assert_keys("(ab)\ncd\nef\ngh\n", "Qmr([xdQq", "d\nef\ngh\n");
}

#[test]
fn test_795_failing_step_does_not_stop_the_replay() {
    assert_keys("ab\ncd\nxx\n", "QfbrzQjghq", "zz\nzd\nxx\n");
}

#[test]
fn test_795_replay_with_a_failing_step_completes_the_scenario() {
    let task = scenario("accept_795", "ab\ncd\n", (0, 0), "zz\nzd\n", (1, 0));
    let mut state = app(vec![task], UserProfile::new(), clock());
    start_first(&mut state);

    press(&mut state, "QfbrzQjghq");

    assert!(completed(&state));
}
