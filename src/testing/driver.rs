//! Scripted driver: physical key events and elapsed time in, state and screen out.
//!
//! It goes through the same path as the running app (key dispatch, `update`, effects, the
//! timer messages of [`timers`], rendering), with fake clocks in place of real ones.

use std::sync::Arc;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, buffer::Cell};

use crate::config::Scenario;
use crate::constants::{ANIMATION_TICK_INTERVAL, COUNTDOWN_TICK_INTERVAL};
use crate::gamification::{ProfileStorage, UserProfile};
use crate::learning::PerformanceTracker;
use crate::testing::update_executing_effects;
use crate::time::{FakeClock, FakeMonotonicClock};
use crate::ui::state::{ConfigState, timers};
use crate::ui::{AppState, Message, Viewport, handle_key_event, render};

const COLUMNS: u16 = 130;
const ROWS: u16 = 45;

/// An app on a test terminal, driven by key presses and elapsed time.
pub struct AppDriver {
    state: AppState,
    clock: Arc<FakeClock>,
    monotonic: Arc<FakeMonotonicClock>,
    terminal: Terminal<TestBackend>,
    /// Time counted towards the next countdown tick.
    countdown: Duration,
}

impl AppDriver {
    /// A freshly started app over `scenarios`, on the mode selection screen.
    ///
    /// # Panics
    ///
    /// Panics if the test terminal cannot be created.
    pub fn new(scenarios: Vec<Scenario>) -> Self {
        let clock = Arc::new(FakeClock::at("2026-01-15T12:00:00Z"));
        let monotonic = Arc::new(FakeMonotonicClock::new());
        let mut state = AppState::with_clocks(
            scenarios,
            UserProfile::new(),
            ProfileStorage::for_test(),
            PerformanceTracker::new(),
            ConfigState::default(),
            clock.clone(),
            monotonic.clone(),
        );
        state.progress.mark_profile_loaded();
        let mut driver = Self {
            state,
            clock,
            monotonic,
            terminal: Terminal::new(TestBackend::new(COLUMNS, ROWS)).expect("test terminal"),
            countdown: Duration::ZERO,
        };
        driver.apply(Message::Resize(Viewport::new(COLUMNS, ROWS)));
        driver
    }

    /// The application state.
    pub fn state(&self) -> &AppState {
        &self.state
    }

    /// The application state, for seeding what a test cannot produce by typing.
    pub fn state_mut(&mut self) -> &mut AppState {
        &mut self.state
    }

    /// The wall clock behind scheduling and day boundaries.
    pub fn clock(&self) -> &FakeClock {
        &self.clock
    }

    /// Type each character of `keys` as its own key press.
    pub fn press(&mut self, keys: &str) {
        for ch in keys.chars() {
            let modifiers = if ch.is_uppercase() {
                KeyModifiers::SHIFT
            } else {
                KeyModifiers::NONE
            };
            self.press_key(KeyCode::Char(ch), modifiers);
        }
    }

    /// Press one key.
    pub fn press_key(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        if let Some(msg) = handle_key_event(KeyEvent::new(code, modifiers), &self.state) {
            self.apply(msg);
        }
    }

    /// Let `duration` pass in animation ticks, applying what each timer owes.
    pub fn advance(&mut self, duration: Duration) {
        let mut remaining = duration;
        while !remaining.is_zero() {
            let step = remaining.min(ANIMATION_TICK_INTERVAL);
            remaining -= step;
            self.monotonic.advance(step);

            if let Some(msg) = timers::due_completion(&self.state) {
                self.apply(msg);
            }
            if timers::due_countdown(&self.state).is_some() {
                self.countdown += step;
                if self.countdown >= COUNTDOWN_TICK_INTERVAL {
                    self.countdown = Duration::ZERO;
                    if let Some(msg) = timers::due_countdown(&self.state) {
                        self.apply(msg);
                    }
                }
            }
            for msg in timers::due_messages(&self.state) {
                self.apply(msg);
            }
        }
    }

    /// Everything on the terminal, row after row.
    pub fn screen(&self) -> String {
        self.terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(Cell::symbol)
            .collect()
    }

    fn apply(&mut self, msg: Message) {
        let description = format!("{msg:?}");
        update_executing_effects(&mut self.state, msg)
            .unwrap_or_else(|error| panic!("{description} failed: {error}"));
        self.terminal
            .draw(|frame| render(frame, &self.state))
            .expect("render succeeds");
    }
}
