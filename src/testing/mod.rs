//! Test utilities module
//!
//! This module is only compiled in test builds and provides shared utilities
//! for creating test fixtures across the codebase.
//!
//! # Example
//!
//! ```rust,no_run
//! use helix_trainer::testing::{ScenarioBuilder, default_test_scenario, empty_test_app_state};
//! use helix_trainer::config::Difficulty;
//!
//! // Create a simple test scenario
//! let scenario = default_test_scenario();
//!
//! // Create a scenario with custom configuration
//! let scenario = ScenarioBuilder::new()
//!     .id("my_test")
//!     .difficulty(Difficulty::Beginner)
//!     .build();
//!
//! // Create an empty app state for testing
//! let state = empty_test_app_state();
//! ```

pub mod app_state;
pub mod driver;
pub mod log_capture;
pub mod scenario;

mod play_through;

// Re-export commonly used items
pub use app_state::{
    TestAppStateBuilder, empty_test_app_state, paused_minigame_return, review_session,
    run_queued_effects, start_scenario_from_menu, started_minigame_data,
    test_app_state_with_scenarios, update_executing_effects,
};
pub use driver::AppDriver;
pub use scenario::{
    ScenarioBuilder, default_test_scenario, test_scenario_with_difficulty, test_scenario_with_id,
};

use crate::config::json_store::QuarantineError;
use crate::config::{CursorRange, CursorSpec, Pos};
use crate::gamification::{PreviousCopy, QuarantineOutcome};
use crate::ids::{CommandId, NormalizedCommand, QuestId, ScenarioId};
use crate::time::{Moment, Zone};
use crate::ui::state::Quarantine;

/// A counted quest goal with `current` of `target` done.
///
/// # Panics
///
/// Panics if `target` is zero.
pub fn progress(target: u32, current: u32) -> crate::gamification::Progress {
    let target = std::num::NonZeroU32::new(target).expect("non-zero target");
    let mut progress = crate::gamification::Progress::new(target);
    progress.advance(current);
    progress
}

/// A single-cursor [`CursorSpec`] at `(row, col)`, panicking on an out-of-range fixture.
///
/// # Panics
///
/// Panics if a coordinate exceeds the scenario position limit.
#[must_use]
pub fn point(row: usize, col: usize) -> CursorSpec {
    CursorSpec::Point(pos(row, col))
}

/// A single-selection [`CursorSpec`] from `anchor` to `head`.
#[must_use]
pub fn selection(anchor: Pos, head: Pos) -> CursorSpec {
    CursorSpec::Range(CursorRange::new(anchor, head))
}

fn pos(row: usize, col: usize) -> Pos {
    Pos::try_from([row, col]).expect("valid position fixture")
}

/// `instant` in a fixed zero-offset zone, so tests do not depend on the machine's `TZ`.
#[must_use]
pub fn moment(instant: chrono::DateTime<chrono::Utc>) -> Moment {
    use chrono::Offset;
    Moment::new(instant, Zone::Fixed(chrono::Utc.fix()))
}

/// The current day in the fixed zone of [`moment`].
#[must_use]
pub fn today() -> crate::time::PlayerDay {
    moment(chrono::Utc::now()).day()
}

/// An easy quest with an explicit XP reward, for tests that assert exact XP.
#[must_use]
pub fn quest(
    id: QuestId,
    quest_type: crate::gamification::QuestType,
    xp_reward: u32,
) -> crate::gamification::Quest {
    let mut quest =
        crate::gamification::Quest::new(id, quest_type, crate::gamification::QuestDifficulty::Easy);
    quest.xp_reward = xp_reward;
    quest
}

/// A completed, rewarded quest, for tests that need a quest done today.
#[must_use]
pub fn rewarded_quest(id: &str) -> crate::gamification::Quest {
    let mut quest = quest(
        qid(id),
        crate::gamification::QuestType::ScenarioCompletion {
            progress: crate::testing::progress(1, 1),
        },
        25,
    );
    quest.mark_rewarded();
    quest
}

/// Recorded actions for fixture strings: each is a Normal-mode command when it
/// parses as one and typed Insert-mode input otherwise, all at time zero.
#[must_use]
pub fn user_actions(raw: &[&str]) -> Vec<crate::game::UserAction> {
    use crate::game::{RecordedAction, UserAction};
    use crate::helix::InsertInput;
    use crate::helix::normal_command::NormalCommand;

    raw.iter()
        .map(|text| {
            let action = NormalCommand::parse(text).map_or_else(
                |_| RecordedAction::Insert(InsertInput::parse(text)),
                RecordedAction::Command,
            );
            UserAction::new(action, std::time::Duration::ZERO)
        })
        .collect()
}

/// Parse a canonical Normal-mode command string, panicking on a bad fixture.
///
/// # Panics
///
/// Panics if `raw` is not a command.
#[must_use]
pub fn normal(raw: &str) -> crate::helix::normal_command::NormalCommand {
    crate::helix::normal_command::NormalCommand::parse(raw).expect("valid command fixture")
}

/// Parse canonical Helix keys, panicking on a bad fixture.
///
/// # Panics
///
/// Panics if `raw` is not a canonical key sequence.
#[must_use]
pub fn keys(raw: &str) -> crate::input::keymap::CanonicalKeys {
    crate::input::keymap::CanonicalKeys::parse(raw.to_owned()).expect("valid keys fixture")
}

/// A quarantined profile with `backup` and no restorable previous copy.
#[must_use]
pub fn quarantine(backup: QuarantineOutcome) -> Quarantine {
    Quarantine {
        backup,
        previous: PreviousCopy::Unavailable,
    }
}

/// A quarantine outcome for a profile whose backup could not be made.
#[must_use]
pub fn failed_backup() -> QuarantineOutcome {
    QuarantineOutcome::Failed(std::sync::Arc::new(QuarantineError::Missing))
}

/// Build a [`ScenarioId`] from a literal, panicking on an invalid test fixture.
///
/// # Panics
///
/// Panics if `raw` is not a valid fixture value.
#[must_use]
pub fn sid(raw: &str) -> ScenarioId {
    ScenarioId::parse(raw).expect("valid scenario id fixture")
}

/// Build a [`QuestId`] from a literal, panicking on an invalid test fixture.
///
/// # Panics
///
/// Panics if `raw` is not a valid fixture value.
#[must_use]
pub fn qid(raw: &str) -> QuestId {
    QuestId::parse(raw).expect("valid quest id fixture")
}

/// Build a [`CommandId`] from a canonical card id literal.
///
/// # Panics
///
/// Panics if `raw` is not a canonical card id.
#[must_use]
pub fn cid(raw: &str) -> CommandId {
    CommandId::from_card_id(raw).expect("canonical card id fixture")
}

/// Build a [`NormalizedCommand`] from a literal, panicking on an invalid test fixture.
///
/// # Panics
///
/// Panics if `raw` is not a valid fixture value.
#[must_use]
pub fn ncmd(raw: &str) -> NormalizedCommand {
    NormalizedCommand::from_raw(raw).expect("valid command fixture")
}
