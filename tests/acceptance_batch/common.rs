//! Shared driver: physical key events in, application state and screen out.

use std::assert_matches;
use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use helix_trainer::config::{
    AppConfig, CursorSpec, Pos, Scenario, ScenarioLoader, ScenarioMetadata, ScoringConfig, Setup,
    Solution, TargetState,
};
use helix_trainer::gamification::{ProfileStorage, UserProfile};
use helix_trainer::ids::ScenarioId;
use helix_trainer::learning::PerformanceTracker;
use helix_trainer::time::{FakeClock, FakeMonotonicClock};
use helix_trainer::ui::state::{ConfigState, MenuData, TaskSession, TypedScreen};
use helix_trainer::ui::{AppState, Message, handle_key_event, render};
use ratatui::{Terminal, backend::TestBackend, buffer::Cell};

/// Late enough in the UTC day that a zone two hours east is already on the next one.
pub(crate) const INSTANT: &str = "2026-01-15T23:00:00Z";

pub(crate) fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::at(INSTANT))
}

pub(crate) fn app(
    scenarios: Vec<Scenario>,
    profile: UserProfile,
    clock: Arc<FakeClock>,
) -> AppState {
    let storage = ProfileStorage::with_path(
        tempfile::tempdir()
            .expect("create temp dir")
            .keep()
            .join("profile.json"),
    );
    let config = ConfigState {
        persistent: AppConfig::default(),
        ..ConfigState::default()
    };
    let mut state = AppState::with_clocks(
        scenarios,
        profile,
        storage,
        PerformanceTracker::new(),
        config,
        clock,
        Arc::new(FakeMonotonicClock::new()),
    );
    state.progress.mark_profile_loaded();
    state
}

pub(crate) fn update(state: &mut AppState, msg: Message) {
    let mut effects = Vec::new();
    let result = helix_trainer::ui::update(state, msg, &mut effects);
    for effect in effects {
        drop(effect.execute(&mut state.progress));
    }
    // Rejected commands surface as errors; the tests assert on the resulting state.
    drop(result);
}

pub(crate) fn key(state: &mut AppState, code: KeyCode, modifiers: KeyModifiers) {
    if let Some(msg) = handle_key_event(KeyEvent::new(code, modifiers), state) {
        update(state, msg);
    }
}

/// Type each character as its own key press.
pub(crate) fn type_keys(state: &mut AppState, keys: &str) {
    for ch in keys.chars() {
        let modifiers = if ch.is_uppercase() {
            KeyModifiers::SHIFT
        } else {
            KeyModifiers::NONE
        };
        key(state, KeyCode::Char(ch), modifiers);
    }
}

pub(crate) fn scenario(
    id: &str,
    setup: &str,
    cursor: (usize, usize),
    target: &str,
    target_cursor: (usize, usize),
) -> Scenario {
    let point = |(row, col): (usize, usize)| {
        CursorSpec::Point(Pos::try_from([row, col]).expect("position in range"))
    };
    Scenario {
        id: ScenarioId::parse(id).expect("valid id"),
        name: id.to_string(),
        description: "acceptance".to_string(),
        setup: Setup {
            file_content: setup.to_string(),
            language: None,
            cursor: point(cursor),
        },
        target: TargetState {
            file_content: target.to_string(),
            cursor: point(target_cursor),
        },
        solution: Solution {
            commands: vec!["d".to_string()],
            description: "acceptance".to_string(),
        },
        hints: vec![],
        scoring: ScoringConfig {
            optimal_count: std::num::NonZeroUsize::MIN,
            max_points: 100,
            tolerance: 0,
        },
        metadata: ScenarioMetadata::default(),
    }
}

/// A scenario solved by `d` from the first column.
pub(crate) fn delete_scenario(id: &str) -> Scenario {
    scenario(id, "ab", (0, 0), "b", (0, 0))
}

pub(crate) fn bundled(id: &str) -> Scenario {
    ScenarioLoader::new()
        .load_from_embedded("en")
        .expect("bundled scenarios load")
        .into_iter()
        .find(|s| s.id.to_string() == id)
        .unwrap_or_else(|| panic!("no bundled scenario {id}"))
}

/// Select the only scenario in the menu and start it.
pub(crate) fn start_first(state: &mut AppState) {
    state.screen = TypedScreen::Menu(MenuData::default());
    update(state, Message::MenuSelect);
    assert_matches!(state.screen, TypedScreen::Task(_), "task started");
}

pub(crate) fn play(scenario: Scenario) -> AppState {
    let mut state = app(vec![scenario], UserProfile::new(), clock());
    start_first(&mut state);
    state
}

pub(crate) fn content(state: &AppState) -> String {
    let TypedScreen::Task(task) = &state.screen else {
        panic!("not on the task screen");
    };
    task.session.playable().current_content()
}

pub(crate) fn is_completed(state: &AppState) -> bool {
    match &state.screen {
        TypedScreen::Task(task) => matches!(task.session, TaskSession::Completed(_)),
        TypedScreen::Results(results) => results.feedback.success(),
        _ => panic!("neither task nor results screen"),
    }
}

pub(crate) fn screen_text(state: &AppState) -> String {
    let mut terminal = Terminal::new(TestBackend::new(130, 45)).expect("test terminal");
    terminal
        .draw(|frame| render(frame, state))
        .expect("render succeeds");
    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(Cell::symbol)
        .collect()
}
