//! #697 (history past 100 attempts), #699 (first-of-day bonus), #713 (streak follows quest completion).

use std::sync::Arc;

use crate::common::{app, clock, delete_scenario, start_first, type_keys, update};
use helix_trainer::gamification::UserProfile;
use helix_trainer::time::{Clock, FakeClock};
use helix_trainer::ui::state::{ResultsData, TypedScreen};
use helix_trainer::ui::{AppState, Message};

const ID: &str = "accept_daily";

fn session(profile: UserProfile, clock: &Arc<FakeClock>) -> AppState {
    app(vec![delete_scenario(ID)], profile, clock.clone())
}

fn complete(state: &mut AppState) -> &ResultsData {
    start_first(state);
    type_keys(state, "d");
    update(state, Message::CompleteScenario);
    let TypedScreen::Results(results) = &state.screen else {
        panic!("completion leads to results");
    };
    results
}

fn first_today_bonus(state: &mut AppState) -> u64 {
    complete(state)
        .xp_breakdown
        .as_ref()
        .expect("xp breakdown")
        .first_today_bonus
}

fn restart(state: &AppState) -> UserProfile {
    let json = serde_json::to_string(&state.progress.profile).expect("serialize");
    serde_json::from_str(&json).expect("deserialize")
}

fn next_local_day(clock: &FakeClock) {
    clock.set_utc_offset_hours(2);
}

#[test]
fn test_699_bonus_is_not_awarded_again_after_restart_on_the_same_day() {
    let clock = clock();
    let mut first = session(UserProfile::new(), &clock);
    assert!(first_today_bonus(&mut first) > 0);

    let mut second = session(restart(&first), &clock);

    assert_eq!(first_today_bonus(&mut second), 0);
}

#[test]
fn test_699_bonus_is_awarded_after_midnight_in_the_same_session() {
    let clock = clock();
    let mut state = session(UserProfile::new(), &clock);
    let bonus = first_today_bonus(&mut state);
    assert!(bonus > 0);
    assert_eq!(first_today_bonus(&mut state), 0);

    next_local_day(&clock);

    assert_eq!(first_today_bonus(&mut state), bonus);
}

#[test]
fn test_697_attempt_after_the_hundredth_is_recorded_on_a_new_day() {
    let clock = clock();
    let mut first = session(UserProfile::new(), &clock);
    complete(&mut first);
    let mut json = serde_json::to_value(&first.progress.profile).expect("serialize");
    let path = format!("/scenario_history/completions/{ID}");
    let record = json.pointer_mut(&path).expect("history record");
    record["attempts"] = 100.into();
    record["attempts_today"] = 100.into();
    record["best_score"] = 50.into();
    record["perfect_count"] = 0.into();
    let profile: UserProfile = serde_json::from_value(json).expect("deserialize");
    next_local_day(&clock);
    let mut state = session(profile, &clock);

    let repeat_penalty = complete(&mut state)
        .xp_breakdown
        .as_ref()
        .expect("xp breakdown")
        .repeat_penalty;

    assert!((repeat_penalty - 1.0).abs() < 1e-6, "got {repeat_penalty}");
    let json = serde_json::to_value(&state.progress.profile).expect("serialize");
    let record = json.pointer(&path).expect("history record");
    assert_eq!(record["attempts"], 101);
    assert_eq!(record["attempts_today"], 1);
    assert_eq!(record["best_score"], 100);
    assert_eq!(record["last_attempt_date"], "2026-01-16");
}

/// A 7 day streak last counted on the session's first day, with today's quests that each
/// need the given number of scenario completions.
fn profile_with_quests(clock: &FakeClock, targets: &[u32]) -> UserProfile {
    let mut profile = UserProfile::new();
    profile.set_current_streak(7);
    profile.set_longest_streak(7);
    profile.set_last_activity(FakeClock::at("2026-01-15T12:00:00Z").now());
    profile.set_last_quest_refresh(clock.now());
    let mut json = serde_json::to_value(&profile).expect("serialize");
    json["daily_quests"] = targets
        .iter()
        .enumerate()
        .map(|(i, target)| {
            serde_json::json!({
                "id": format!("accept_quest_{i}"),
                "quest_type": { "ScenarioCompletion": { "target": target, "current": 0 } },
                "difficulty": "Easy",
                "xp_reward": 25,
                "status": "InProgress",
            })
        })
        .collect();
    let profile: UserProfile = serde_json::from_value(json).expect("deserialize");
    assert_eq!(profile.daily_quests().len(), targets.len());
    profile
}

/// A session opened on one day that is still running on the next one.
fn session_past_midnight(targets: &[u32]) -> AppState {
    let clock = clock();
    let state = session(profile_with_quests(&clock, targets), &clock);
    next_local_day(&clock);
    state
}

fn completed_quests(state: &AppState) -> usize {
    state.progress.profile.completed_quests_today().count()
}

#[test]
fn test_713_quest_completed_in_training_counts_the_day_exactly_once() {
    let mut state = session_past_midnight(&[1, 2]);
    assert_eq!(state.progress.profile.current_streak(), 7);

    complete(&mut state);
    assert_eq!(completed_quests(&state), 1);
    assert_eq!(state.progress.profile.current_streak(), 8);

    complete(&mut state);
    assert_eq!(completed_quests(&state), 2);
    assert_eq!(state.progress.profile.current_streak(), 8);
}

#[test]
fn test_713_quest_completed_in_arcade_counts_the_day() {
    let mut state = session_past_midnight(&[1]);
    update(&mut state, Message::SelectArcadeMode);
    for _ in 0..3 {
        update(&mut state, Message::MiniGameTick);
    }

    type_keys(&mut state, "d");

    assert_eq!(completed_quests(&state), 1);
    assert_eq!(state.progress.profile.current_streak(), 8);
}

#[test]
fn test_713_completion_without_a_completed_quest_does_not_count_the_day() {
    let mut state = session_past_midnight(&[]);

    complete(&mut state);
    update(&mut state, Message::BackToMenu);

    assert_eq!(state.progress.profile.current_streak(), 7);
}
