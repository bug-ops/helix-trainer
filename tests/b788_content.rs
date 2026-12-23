//! P2-P4 batch: completion rule, scenario view format, quest text, Miri filter, arcade score
//! (#800, #785, #804, #787, #805).

#[path = "b788/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod b788;
#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;

use b788::{completed, load_toml, press, scenario_toml};
use common::{app, bundled, clock, delete_scenario, play, type_keys, update};
use helix_trainer::gamification::{Progress, Quest, QuestDifficulty, QuestType, UserProfile};
use helix_trainer::ids::QuestId;
use helix_trainer::ui::{Message, text};
use std::num::NonZeroU32;

#[test]
fn test_800_search_and_n_without_alt_star_does_not_complete() {
    let mut state = play(bundled("search_selection_001"));

    press(&mut state, "/count<Enter>nnn");

    assert!(!completed(&state));
}

/// Passes before the change: the documented solution must keep working.
#[test]
fn test_800_documented_solution_completes() {
    let mut state = play(bundled("search_selection_001"));

    press(&mut state, "miw<A-*>n");

    assert!(completed(&state));
}

fn view_fixture(metadata: &str) -> String {
    scenario_toml("abc", (0, 0), (0, 1), "\"l\"", metadata)
}

#[track_caller]
fn assert_view_rejected(bad: &str, good: &str) {
    load_toml(&view_fixture(good)).expect("the valid form loads");
    assert!(load_toml(&view_fixture(bad)).is_err(), "accepted: {bad}");
}

#[test]
fn test_785_top_target_needs_pinned_rows() {
    assert_view_rejected(
        "[scenarios.metadata.view]\ntarget = \"top\"",
        "[scenarios.metadata.view]\nrows = 24\ntarget = \"top\"",
    );
}

#[test]
fn test_785_middle_target_needs_pinned_cols() {
    assert_view_rejected(
        "[scenarios.metadata.view]\nrows = 24\ntarget = \"middle\"",
        "[scenarios.metadata.view]\ncols = 40\ntarget = \"middle\"",
    );
}

#[test]
fn test_785_unknown_view_field_is_rejected() {
    assert_view_rejected(
        "[scenarios.metadata.view]\nrows = 24\nheight = 1",
        "[scenarios.metadata.view]\nrows = 24",
    );
}

#[test]
fn test_800_all_taught_rule_needs_taught_commands() {
    assert_view_rejected(
        "completion = \"after_all_taught_commands\"",
        "completion = \"after_all_taught_commands\"\ncommands_taught = [\"l\"]",
    );
}

/// Every bundled scenario that depends on the view size pins it.
#[test]
fn test_785_scenarios_with_view_commands_pin_the_view() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios/en");
    let mut unpinned = Vec::new();
    for dir in std::fs::read_dir(root).expect("scenario directory") {
        for file in std::fs::read_dir(dir.expect("entry").path()).expect("category") {
            let text = std::fs::read_to_string(file.expect("entry").path()).expect("readable");
            let table: toml::Table = toml::from_str(&text).expect("valid TOML");
            for s in table["scenarios"].as_array().expect("scenarios") {
                let used = |names: &[&str]| {
                    s["solution"]["commands"]
                        .as_array()
                        .expect("commands")
                        .iter()
                        .filter_map(toml::Value::as_str)
                        .map(|c| c.trim_start_matches(|c: char| c.is_ascii_digit()))
                        .any(|c| names.contains(&c))
                };
                let view = s.get("metadata").and_then(|m| m.get("view"));
                let pinned = |key: &str| view.and_then(|v| v.get(key)).is_some();
                let rows = used(&[
                    "Ctrl-d", "Ctrl-u", "Ctrl-f", "Ctrl-b", "zj", "zk", "zz", "zt", "zb",
                ]);
                if (rows && !pinned("rows")) || (used(&["zm"]) && !pinned("cols")) {
                    unpinned.push(s["id"].to_string());
                }
            }
        }
    }
    assert!(unpinned.is_empty(), "{unpinned:?}");
}

fn completion_quest(id: &str, target: u32) -> String {
    text::quest_description(&Quest::new(
        QuestId::parse(id).expect("valid id"),
        QuestType::ScenarioCompletion {
            progress: Progress::new(NonZeroU32::new(target).expect("nonzero")),
        },
        QuestDifficulty::Easy,
    ))
}

#[test]
fn test_804_plural_target_reads_plural() {
    for id in ["scenario_1_easy", "scenario_2_medium", "scenario_10_hard"] {
        let shown = completion_quest(id, 3);
        assert!(shown.contains("3 scenarios"), "{id}: {shown}");
    }
}

#[test]
fn test_804_single_target_reads_singular() {
    for id in ["scenario_1_easy", "scenario_10_hard"] {
        let shown = completion_quest(id, 1);
        assert!(
            shown.contains("1 scenario") && !shown.contains("scenarios"),
            "{id}: {shown}"
        );
    }
}

#[test]
fn test_787_miri_skips_the_slow_tests() {
    let workflow = include_str!("../.github/workflows/miri.yml");
    for filter in [
        "ui::render::",
        "hx_golden_table_tests::",
        "live_cap_tests::",
        "macro_tests::test_stored_macro_is_closed_in_normal_mode_for_any_length",
        "test_select_regex_truncates_to_max_matches",
    ] {
        assert!(workflow.contains(filter), "not filtered: {filter}");
    }
}

/// Passes before the change (#805 is a missing test); it fails when efficiency is multiplied.
#[test]
fn test_805_inefficient_arcade_solve_is_not_perfect() {
    let mut state = app(
        vec![delete_scenario("accept_805")],
        UserProfile::new(),
        clock(),
    );
    update(&mut state, Message::SelectArcadeMode);
    for _ in 0..3 {
        update(&mut state, Message::MiniGameTick);
    }

    type_keys(&mut state, ";;;d");
    update(&mut state, Message::MiniGameNextScenario);

    let session = state.minigame_session().expect("on the mini-game screen");
    let breakdown = session.last_score_breakdown().expect("scored");
    assert_eq!(breakdown.efficiency_bonus, 0);
    assert_eq!(
        breakdown.total,
        breakdown.base_points + breakdown.time_bonus + breakdown.combo_bonus
    );
}
