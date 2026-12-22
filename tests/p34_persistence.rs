//! P3-P4 batch, persisted data and quest notices (#667, #669, #677, #637, #638).

#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;

use std::num::NonZeroU32;
use std::time::Duration;

use common::{app, clock, delete_scenario, scenario, start_first, type_keys, update};
use helix_trainer::config::{ConfigStorage, QuestLoader};
use helix_trainer::gamification::{
    ProfileStorage, Progress, Quest, QuestDifficulty, QuestType, UserProfile,
};
use helix_trainer::ids::{QuestId, ScenarioId};
use helix_trainer::learning::ProgressTracker;
use helix_trainer::time::Clock;
use helix_trainer::ui::state::{QuestEvent, TypedScreen};
use helix_trainer::ui::{Message, text};
use serde_json::{Value, json};
use tempfile::TempDir;

const BOM: &str = "\u{feff}";

#[test]
fn test_667_profile_with_a_byte_order_mark_loads() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("profile.json");
    let mut profile = serde_json::to_value(UserProfile::new()).expect("serialize");
    profile["total_scenarios_completed"] = 7.into();
    let text = format!("{BOM}{}", json!({ "profile": profile }));
    std::fs::write(&path, text).expect("write profile");

    let loaded = ProfileStorage::with_path(&path).load();

    let loaded = serde_json::to_value(loaded.expect("profile loads")).expect("serialize");
    assert_eq!(loaded["total_scenarios_completed"], 7);
}

#[test]
fn test_667_config_with_a_byte_order_mark_loads() {
    let dir = TempDir::new().expect("temp dir");
    let path = dir.path().join("config.json");
    let text = format!(
        "{BOM}{}",
        r#"{"config":{"enable_arrow_keys_in_normal_mode":true}}"#
    );
    std::fs::write(&path, text).expect("write config");

    let config = ConfigStorage::with_path(&path)
        .load()
        .expect("config loads");

    assert!(config.enable_arrow_keys_in_normal_mode);
}

#[test]
fn test_669_equal_profiles_serialize_to_equal_bytes() {
    let mut source = serde_json::to_value(UserProfile::new()).expect("serialize");
    source["achievements_unlocked"] = json!([
        "Streak7Days",
        "Streak30Days",
        "Streak90Days",
        "Streak365Days",
        "FirstPerfect",
        "Flash",
        "SpeedDemon",
    ]);
    let source = source.to_string();
    let reserialize = || {
        let profile: UserProfile = serde_json::from_str(&source).expect("deserialize");
        serde_json::to_string(&profile).expect("serialize")
    };

    let first = reserialize();

    for _ in 0..8 {
        assert_eq!(reserialize(), first);
    }
}

fn only_quest(quest: Quest, now: helix_trainer::time::Timestamp) -> UserProfile {
    let mut profile = UserProfile::new();
    profile.set_daily_quests(vec![quest]);
    profile.set_last_quest_refresh(now);
    profile
}

#[test]
fn test_677_practice_seconds_survive_a_restart() {
    let clock = clock();
    let quest = Quest::new(
        QuestId::parse("accept_time").expect("quest id"),
        QuestType::TimeInvested {
            progress: Progress::new(NonZeroU32::new(5).expect("non-zero")),
        },
        QuestDifficulty::Easy,
    );
    let practise = |state: &mut helix_trainer::ui::AppState, seconds| {
        update(
            state,
            Message::UpdateQuestProgress(QuestEvent::ScenarioCompleted {
                id: ScenarioId::parse("accept_time").expect("scenario id"),
                duration: Duration::from_secs(seconds),
            }),
        );
    };
    let mut first = app(vec![], only_quest(quest, clock.now()), clock.clone());
    practise(&mut first, 50);
    let saved = serde_json::to_string(&first.progress.profile).expect("serialize");
    let mut second = app(
        vec![],
        serde_json::from_str(&saved).expect("deserialize"),
        clock,
    );

    practise(&mut second, 20);

    let quest = &second.progress.profile.daily_quests()[0];
    assert_eq!(
        quest.id.as_str(),
        "accept_time",
        "the quest under test is still active"
    );
    assert_eq!(quest.quest_type().current(), 1);
}

#[test]
fn test_637_results_notice_uses_the_quest_description() {
    let clock = clock();
    let templates = QuestLoader::new()
        .load_from_embedded("en")
        .expect("quest templates");
    let quest = templates
        .iter()
        .map(Quest::from)
        .find(|q| matches!(q.quest_type(), QuestType::SpeedRun { .. }))
        .expect("a speed run template");
    let QuestType::SpeedRun { scenario_id, .. } = quest.quest_type() else {
        unreachable!("filtered above");
    };
    let task = scenario(scenario_id.as_str(), "ab", (0, 0), "b", (0, 0));
    let expected = text::quest_description(&quest);
    let mut state = app(vec![task], only_quest(quest, clock.now()), clock);
    start_first(&mut state);

    type_keys(&mut state, "d");
    update(&mut state, Message::CompleteScenario);

    let TypedScreen::Results(results) = &state.screen else {
        panic!("completion leads to results");
    };
    let notices: Vec<&str> = results
        .quest_changes
        .iter()
        .map(|c| c.quest_description.as_str())
        .collect();
    assert_eq!(notices, [expected.as_str()]);
}

#[test]
fn test_638_attempt_is_appended_to_the_review_log() {
    let mut state = app(
        vec![delete_scenario("accept_log")],
        UserProfile::new(),
        clock(),
    );
    let log_path = state
        .progress
        .storage
        .path()
        .with_file_name("review_log.jsonl");
    start_first(&mut state);

    type_keys(&mut state, "d");
    update(&mut state, Message::CompleteScenario);

    let log = std::fs::read_to_string(log_path).expect("review log next to the profile");
    let events: Vec<Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON object per line"))
        .collect();
    assert_eq!(events.len(), 1, "one event per attempt: {log}");
    assert_eq!(events[0]["command"], "d");
    assert!(
        ["again", "hard", "good", "easy"]
            .iter()
            .any(|rating| events[0]["rating"] == *rating),
        "{log}"
    );
    assert!(events[0].get("at").is_some(), "{log}");
}
