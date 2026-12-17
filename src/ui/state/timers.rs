//! What the event loop's timers owe the state.
//!
//! Each function is pure: it reads [`AppState`] and names the messages that are due, so the
//! event loop and the scripted test driver apply the same ones in the same order.

use crate::constants::SUCCESS_SCREEN_DELAY;
use crate::minigame::MiniGameSession;
use crate::ui::state::{AppState, Message};

/// The message ending the success screen, once its delay has elapsed.
///
/// Checked on every iteration of the event loop.
pub fn due_completion(state: &AppState) -> Option<Message> {
    let task = state.screen.completed_task()?;
    let shown = state
        .progress
        .monotonic_now()
        .duration_since(task.completed_at);
    (shown >= SUCCESS_SCREEN_DELAY).then_some(Message::CompleteScenario)
}

/// The message the one-second countdown timer owes a mini-game that is counting down.
pub fn due_countdown(state: &AppState) -> Option<Message> {
    state
        .minigame_session()
        .is_some_and(|session| session.state().is_countdown())
        .then_some(Message::MiniGameTick)
}

/// The messages due on the fast (animation) timer, in the order to apply them.
pub fn due_messages(state: &AppState) -> Vec<Message> {
    let mut due = Vec::new();
    if let Some(session) = state.minigame_session() {
        due.extend(due_minigame_message(session));
    }
    due.push(Message::CleanupNotifications);
    due
}

/// At most one mini-game message is due: each one changes the phase the others test.
///
/// The session-level time limit (e.g. Arcade's 60s) takes priority over a per-scenario timeout,
/// and is checked during the between-scenario transition too, so a run cannot overrun it by the
/// transition delay.
fn due_minigame_message(session: &MiniGameSession) -> Option<Message> {
    let phase = session.state();
    if (phase.is_playing() || phase.is_transition()) && session.is_session_expired() {
        Some(Message::MiniGameSessionTimeout)
    } else if phase.is_playing() && session.is_timed_out() {
        Some(Message::MiniGameTimeout)
    } else {
        session
            .should_advance_to_next()
            .then_some(Message::MiniGameNextScenario)
    }
}
