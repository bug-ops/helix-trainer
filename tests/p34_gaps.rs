//! P3-P4 batch, cases that surviving mutants and coverage showed to be unpinned (#718, #764, #782).
//! Expected buffers follow hx 25.07.1.

#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;
#[path = "p34/keys.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod keys;

use common::{app, clock, scenario, type_keys, update};
use helix_trainer::gamification::UserProfile;
use helix_trainer::helix::AnyModeSimulator;
use helix_trainer::ui::Message;
use keys::assert_rust_keys;

// The key handler cancels `mi` + alphanumeric itself, so only a command string reaches this guard.
#[track_caller]
fn assert_object_is_ignored(command: &str) {
    let mut sim = AnyModeSimulator::new("x abc x\n".to_string());
    for step in ["l", "l", "l", command, "d"] {
        sim.execute_command(step).expect(step);
    }

    assert_eq!(sim.to_snapshot().content(), "x ac x\n", "{command}");
}

#[test]
fn test_718_inside_an_alphanumeric_character_changes_nothing() {
    assert_object_is_ignored("mix");
}

#[test]
fn test_718_around_an_alphanumeric_character_changes_nothing() {
    assert_object_is_ignored("max");
}

#[test]
fn test_764_arcade_reports_a_missing_pair_after_from() {
    let task = scenario("accept_arcade_mr", "abc", (0, 0), "bc", (0, 0));
    let mut state = app(vec![task], UserProfile::new(), clock());
    update(&mut state, Message::SelectArcadeMode);
    for _ in 0..3 {
        update(&mut state, Message::MiniGameTick);
    }

    type_keys(&mut state, "mr(d");

    let session = state.minigame_session().expect("on the mini-game screen");
    assert_eq!(session.stats().scenarios_completed, 1, "`d` ran on its own");
}

#[test]
fn test_782_doc_comment_tag_is_a_node_of_its_own() {
    assert_rust_keys(
        "/// x, <b> (d)\nfn f() {}\n",
        "f,;mmd",
        "/// x, <b> (d\nfn f() {}\n",
    );
}
