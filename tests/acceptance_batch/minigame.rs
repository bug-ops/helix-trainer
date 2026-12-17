//! #724 (Daily Challenge ends) and #698 (arcade completion bookkeeping).

use crate::common::{app, clock, delete_scenario, screen_text, type_keys, update};
use helix_trainer::config::Scenario;
use helix_trainer::gamification::UserProfile;
use helix_trainer::minigame::{ActiveMiniScenario, MiniGameSession};
use helix_trainer::ui::{AppState, Message};

fn session(state: &AppState) -> &MiniGameSession {
    state.minigame_session().expect("on the mini-game screen")
}

fn count_down(state: &mut AppState) {
    for _ in 0..3 {
        update(state, Message::MiniGameTick);
    }
    assert!(
        session(state).state().is_playing(),
        "playing after countdown"
    );
}

fn start_challenge() -> AppState {
    let scenarios: Vec<Scenario> = (0..12)
        .map(|i| delete_scenario(&format!("accept_{i}")))
        .collect();
    let mut state = app(scenarios, UserProfile::new(), clock());
    update(&mut state, Message::ModeSelectionDown);
    update(&mut state, Message::ModeSelectionSelect);
    update(&mut state, Message::ModeSelectionDown);
    update(&mut state, Message::ModeSelectionDown);
    update(&mut state, Message::ModeSelectionSelect);
    assert!(session(&state).mode().is_challenge());
    count_down(&mut state);
    state
}

fn solve_and_advance(state: &mut AppState) {
    type_keys(state, "d");
    update(state, Message::MiniGameNextScenario);
}

#[test]
fn test_724_challenge_ends_after_tenth_solved_scenario() {
    let mut state = start_challenge();
    let lives = session(&state).stats().lives();

    for _ in 0..10 {
        solve_and_advance(&mut state);
    }

    assert!(session(&state).state().is_game_over(), "run is over");
    assert!(session(&state).current_scenario().is_none());

    update(&mut state, Message::MiniGameTimeout);
    let summary = session(&state).stats();
    assert_eq!(summary.lives(), lives, "no life is lost after the run");
    assert_eq!(summary.scenarios_completed, 10);
    assert_eq!(summary.scenarios_failed, 0);
    assert_eq!(state.progress.profile.minigame_games_played(), 1);
    assert!(screen_text(&state).contains("CHALLENGE COMPLETE"));
}

#[test]
fn test_724_challenge_ends_when_last_scenario_times_out_with_lives_left() {
    let mut state = start_challenge();
    let lives = session(&state).stats().lives();

    for _ in 0..9 {
        solve_and_advance(&mut state);
    }
    update(&mut state, Message::MiniGameTimeout);
    update(&mut state, Message::MiniGameNextScenario);

    assert!(session(&state).state().is_game_over(), "run is over");
    update(&mut state, Message::MiniGameTimeout);
    assert_eq!(session(&state).stats().lives(), lives - 1);
    assert_eq!(state.progress.profile.minigame_games_played(), 1);
}

#[test]
fn test_698_arcade_completion_within_tolerance_is_recorded_like_training() {
    let mut scenario = delete_scenario("accept_tolerance");
    scenario.scoring.tolerance = 1;
    let id = scenario.id.to_string();
    let mut state = app(vec![scenario], UserProfile::new(), clock());
    update(&mut state, Message::SelectArcadeMode);
    count_down(&mut state);

    type_keys(&mut state, ";d");

    assert_eq!(
        session(&state)
            .current_scenario()
            .map(ActiveMiniScenario::action_count),
        Some(2)
    );
    let profile = &state.progress.profile;
    assert_eq!(profile.scenarios_completed(), 1);
    assert_eq!(
        profile.perfect_scenarios(),
        1,
        "tolerance counts as perfect"
    );
    assert_eq!(profile.commands_executed(), 2);
    let json = serde_json::to_value(profile).expect("profile serializes");
    assert!(
        json.to_string()
            .contains(&format!("\"scenario_id\":\"{id}\"")),
        "arcade writes the scenario history"
    );
}
