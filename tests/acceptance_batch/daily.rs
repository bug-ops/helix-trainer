//! #697 (history past 100 attempts), #699 (first-of-day bonus), #713 (streak in a long session).

use std::sync::Arc;

use crate::common::{app, clock, delete_scenario, start_first, type_keys, update};
use helix_trainer::gamification::{StreakChange, StreakManager, UserProfile};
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

fn profile_with_streak(clock: &FakeClock) -> UserProfile {
    let mut profile = UserProfile::new();
    profile.set_current_streak(7);
    profile.set_longest_streak(7);
    profile.set_last_activity(clock.now());
    profile
}

#[test]
fn test_713_training_completion_after_midnight_extends_the_streak() {
    let clock = clock();
    let mut state = session(profile_with_streak(&clock), &clock);
    next_local_day(&clock);

    complete(&mut state);

    assert_eq!(state.progress.profile.current_streak(), 8);
    let change = StreakManager::update_streak(&mut state.progress.profile, clock.moment());
    assert!(!matches!(change, StreakChange::Broken { .. }));
}

#[test]
fn test_713_arcade_completion_after_midnight_extends_the_streak() {
    let clock = clock();
    let mut state = session(profile_with_streak(&clock), &clock);
    update(&mut state, Message::SelectArcadeMode);
    for _ in 0..3 {
        update(&mut state, Message::MiniGameTick);
    }
    next_local_day(&clock);

    type_keys(&mut state, "d");

    assert_eq!(state.progress.profile.current_streak(), 8);
}
