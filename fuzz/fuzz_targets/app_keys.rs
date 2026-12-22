//! `AppState` must never panic, whatever is typed on the task, arcade and review screens.
//!
//! The input is cut into episodes. The first three bytes of an episode open a screen; each
//! further byte is a key press or a pause, followed by the timers the event loop would run.

#![no_main]

use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use helix_trainer::config::{AppConfig, Scenario, ScenarioLoader};
use helix_trainer::gamification::{ProfileStorage, UserProfile};
use helix_trainer::ids::CommandId;
use helix_trainer::learning::{AttemptOutcome, PerformanceTracker};
use helix_trainer::time::{FakeClock, FakeMonotonicClock};
use helix_trainer::ui::state::{ConfigState, timers};
use helix_trainer::ui::{AppState, Message, NavTarget, handle_key_event, update};
use libfuzzer_sys::fuzz_target;

const MAX_EPISODES: usize = 4;
const MAX_KEYS_PER_EPISODE: usize = 64;
/// The screen byte and two bytes choosing the task.
const EPISODE_HEADER: usize = 3;

static SCENARIOS: LazyLock<Vec<Scenario>> = LazyLock::new(|| {
    ScenarioLoader::new()
        .load_from_embedded("en")
        .expect("bundled scenarios load")
});

enum Step {
    Press(KeyEvent),
    Wait(Duration),
}

impl From<u8> for Step {
    fn from(byte: u8) -> Self {
        let press = |code, modifiers| Self::Press(KeyEvent::new(code, modifiers));
        let letter = |offset: u8| KeyCode::Char(char::from(b'a' + offset));
        match byte {
            0x00 => press(KeyCode::Esc, KeyModifiers::NONE),
            0x01 => press(KeyCode::Enter, KeyModifiers::NONE),
            0x02 => press(KeyCode::Tab, KeyModifiers::NONE),
            0x03 => press(KeyCode::Backspace, KeyModifiers::NONE),
            0x04 => press(KeyCode::Delete, KeyModifiers::NONE),
            0x05 => press(KeyCode::Up, KeyModifiers::NONE),
            0x06 => press(KeyCode::Down, KeyModifiers::NONE),
            0x07 => press(KeyCode::Left, KeyModifiers::NONE),
            0x08 => press(KeyCode::Right, KeyModifiers::NONE),
            // Text outside ASCII: accented, wide, astral and combining characters.
            0x09..=0x1f | 0x7f => {
                let chars = ['é', 'ß', '中', '👍', '\u{301}'];
                let ch = chars[usize::from(byte) % chars.len()];
                press(KeyCode::Char(ch), KeyModifiers::NONE)
            }
            0x20..=0x7e => {
                let ch = char::from(byte);
                let modifiers = if ch.is_ascii_uppercase() {
                    KeyModifiers::SHIFT
                } else {
                    KeyModifiers::NONE
                };
                press(KeyCode::Char(ch), modifiers)
            }
            0x80..=0x99 => press(letter(byte - 0x80), KeyModifiers::CONTROL),
            0x9a..=0xb3 => press(letter(byte - 0x9a), KeyModifiers::ALT),
            0xb4..=0xbf => {
                let punctuation = *b";,.*`:()-_|!";
                let ch = char::from(punctuation[usize::from(byte - 0xb4)]);
                press(KeyCode::Char(ch), KeyModifiers::ALT)
            }
            0xc0.. => Self::Wait(Duration::from_millis(100) * u32::from(byte - 0xc0)),
        }
    }
}

/// A state with a throwaway profile and a few reviews already due.
fn app(dir: &Path, monotonic: Arc<FakeMonotonicClock>) -> AppState {
    let clock = Arc::new(FakeClock::at("2026-01-15T12:00:00Z"));
    let mut state = AppState::with_clocks(
        SCENARIOS.clone(),
        UserProfile::new(),
        ProfileStorage::with_path(dir.join("profile.json")),
        PerformanceTracker::new(),
        ConfigState {
            persistent: AppConfig::default(),
            ..ConfigState::default()
        },
        clock.clone(),
        monotonic,
    );
    state.progress.mark_profile_loaded();
    for command in CommandId::from_actions(["x", "d", "w", "f", "u", "%", "c"]) {
        state.progress.performance_tracker.record_attempt(
            &command,
            Duration::from_secs(1),
            AttemptOutcome::Failed,
            Duration::from_secs(1),
        );
    }
    clock.advance_days(400);
    state
}

fn send(state: &mut AppState, message: Message) {
    let mut effects = Vec::new();
    // A rejected message is a normal outcome; only a panic is a finding.
    let _ = update(state, message, &mut effects);
    for effect in effects {
        // Effects that need the event loop's runtime are handed back and dropped here.
        drop(effect.execute(&mut state.progress));
    }
}

fn run_timers(state: &mut AppState) {
    if let Some(message) = timers::due_completion(state) {
        send(state, message);
    }
    if let Some(message) = timers::due_countdown(state) {
        send(state, message);
    }
    for message in timers::due_messages(state) {
        send(state, message);
    }
}

fn open(state: &mut AppState, screen: u8, task: u16) {
    match screen % 3 {
        0 => {
            send(state, Message::NavigateTo(NavTarget::MainMenu));
            let line = 1 + usize::from(task) % state.scenario_count().max(1);
            send(state, Message::MenuJumpTo(line));
            send(state, Message::MenuSelect);
        }
        1 => {
            send(state, Message::NavigateTo(NavTarget::ModeSelection));
            send(state, Message::SelectArcadeMode);
        }
        _ => send(state, Message::StartReviewSession),
    }
}

fuzz_target!(|data: &[u8]| {
    let dir = tempfile::tempdir().expect("temporary directory");
    let monotonic = Arc::new(FakeMonotonicClock::new());
    let mut state = app(dir.path(), monotonic.clone());

    let episodes = data.chunks(EPISODE_HEADER + MAX_KEYS_PER_EPISODE);
    for episode in episodes.take(MAX_EPISODES) {
        let [screen, high, low, keys @ ..] = episode else {
            break;
        };
        open(&mut state, *screen, u16::from_be_bytes([*high, *low]));
        for &byte in keys {
            match Step::from(byte) {
                Step::Press(key) => {
                    monotonic.advance(Duration::from_millis(10));
                    if let Some(message) = handle_key_event(key, &state) {
                        send(&mut state, message);
                    }
                }
                Step::Wait(pause) => monotonic.advance(pause),
            }
            run_timers(&mut state);
        }
    }
});
