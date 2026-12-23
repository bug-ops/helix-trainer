//! Holdout, P2-P4 batch, completion that needs every taught command (#800).

#[path = "b788/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod b788;
#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;

use b788::{completed, load_toml, press, scenario_toml};
use common::play;
use helix_trainer::gamification::{Progress, Quest, QuestDifficulty, QuestType};
use helix_trainer::ids::QuestId;
use helix_trainer::ui::text;
use std::num::NonZeroU32;

#[test]
fn test_800_every_taught_command_is_required() {
    let toml = scenario_toml(
        "abc",
        (0, 0),
        (0, 1),
        "\"l\"",
        "completion = \"after_all_taught_commands\"\ncommands_taught = [\"l\", \"h\"]",
    );
    let mut state = play(load_toml(&toml).expect("the rule loads"));

    press(&mut state, "l");
    assert!(!completed(&state), "h was never used");

    press(&mut state, "hl");
    assert!(completed(&state));
}

#[test]
fn test_804_target_of_two_reads_plural() {
    let shown = text::quest_description(&Quest::new(
        QuestId::parse("scenario_1_easy").expect("valid id"),
        QuestType::ScenarioCompletion {
            progress: Progress::new(NonZeroU32::new(2).expect("nonzero")),
        },
        QuestDifficulty::Easy,
    ));

    assert!(shown.contains("2 scenarios"), "{shown}");
}

#[test]
fn test_785_bottom_target_needs_pinned_rows() {
    let fixture = |view: &str| scenario_toml("abc", (0, 0), (0, 1), "\"l\"", view);
    load_toml(&fixture(
        "[scenarios.metadata.view]\nrows = 24\ntarget = \"bottom\"",
    ))
    .expect("the valid form loads");

    assert!(load_toml(&fixture("[scenarios.metadata.view]\ntarget = \"bottom\"")).is_err());
}
