//! Every finite game mode played to its natural end through [`AppDriver`].

use std::assert_matches;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyModifiers};

use crate::config::Scenario;
use crate::constants::SUCCESS_SCREEN_DELAY;
use crate::learning::AttemptOutcome;
use crate::minigame::{MiniGameState, RunEnd};
use crate::testing::{AppDriver, ScenarioBuilder, cid};
use crate::ui::state::TypedScreen;

const COUNTDOWN: Duration = Duration::from_secs(3);
/// A little more than the pause between two mini-game scenarios.
const TRANSITION: Duration = Duration::from_millis(1100);

/// Scenarios each solved by `d`, so it does not matter which one a mode picks.
fn scenarios(count: usize) -> Vec<Scenario> {
    (0..count)
        .map(|index| {
            ScenarioBuilder::new()
                .id(format!("delete_{index}"))
                .setup_content("ab")
                .setup_cursor(0, 0)
                .target_content("b")
                .target_cursor(0, 0)
                .optimal_count(1)
                .build()
        })
        .collect()
}

/// Start the arcade submenu entry `index` and sit out the countdown.
fn start_minigame(index: usize) -> AppDriver {
    let mut app = AppDriver::new(scenarios(12));
    app.press("j");
    app.press_key(KeyCode::Enter, KeyModifiers::NONE);
    app.press(&"j".repeat(index));
    app.press_key(KeyCode::Enter, KeyModifiers::NONE);
    app.advance(COUNTDOWN);
    assert_eq!(state_of(&app), MiniGameState::Playing);
    app
}

fn state_of(app: &AppDriver) -> MiniGameState {
    app.state().minigame_session().expect("a run").state()
}

fn run_end(app: &AppDriver) -> Option<RunEnd> {
    app.state().minigame_session().expect("a run").run_end()
}

fn solve(app: &mut AppDriver) {
    app.press("d");
    app.advance(TRANSITION);
}

#[test]
fn daily_challenge_ends_after_its_lineup() {
    let mut app = start_minigame(2);

    for _ in 0..10 {
        assert_eq!(run_end(&app), None);
        solve(&mut app);
    }

    assert_eq!(run_end(&app), Some(RunEnd::LineupExhausted));
    assert!(app.screen().contains("CHALLENGE COMPLETE"));
}

#[test]
fn survival_ends_when_the_life_is_lost() {
    let mut app = start_minigame(1);
    solve(&mut app);
    solve(&mut app);

    app.advance(Duration::from_secs(60));

    assert_eq!(run_end(&app), Some(RunEnd::OutOfLives));
    assert!(app.screen().contains("GAME OVER"));
}

#[test]
fn arcade_ends_when_the_session_time_is_up() {
    let mut app = start_minigame(0);

    for _ in 0..100 {
        if run_end(&app).is_some() {
            break;
        }
        solve(&mut app);
    }

    assert_eq!(run_end(&app), Some(RunEnd::SessionTimeUp));
    assert!(app.screen().contains("GAME OVER"));
}

#[test]
fn training_completion_reaches_the_results_screen() {
    let mut app = AppDriver::new(scenarios(1));
    app.press_key(KeyCode::Enter, KeyModifiers::NONE);
    app.press_key(KeyCode::Enter, KeyModifiers::NONE);

    app.press("d");
    app.advance(SUCCESS_SCREEN_DELAY);

    let TypedScreen::Results(results) = &app.state().screen else {
        panic!("not on the results screen");
    };
    assert!(results.feedback.success());
}

#[test]
fn key_history_shows_an_arrow_key() {
    let mut app = AppDriver::new(scenarios(1));
    app.press_key(KeyCode::Enter, KeyModifiers::NONE);
    app.press_key(KeyCode::Enter, KeyModifiers::NONE);
    app.press("i");

    app.press_key(KeyCode::Left, KeyModifiers::NONE);

    assert!(app.screen().contains('←'));
}

#[test]
fn review_session_ends_after_the_last_due_command() {
    let mut app = AppDriver::new(scenarios(1));
    for command in ["h", "j"] {
        app.state_mut().progress.performance_tracker.record_attempt(
            &cid(command),
            Duration::from_secs(1),
            AttemptOutcome::Succeeded,
            Duration::from_secs(1),
        );
    }
    app.clock()
        .advance(std::time::Duration::from_hours(365 * 24));

    app.press("r");
    app.press("s");
    assert_matches!(app.state().screen, TypedScreen::Review(_));
    app.press("f");

    assert_matches!(app.state().screen, TypedScreen::Menu(_));
    assert!(app.state().progress.profile.total_xp() > 0);
    assert!(app.state().ui.notifications.count() > 0);
}
