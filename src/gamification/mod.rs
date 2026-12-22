//! Gamification system for habit formation through daily engagement
//!
//! Implements daily quests, XP/leveling, streaks, and achievements

#![cfg_attr(
    not(test),
    warn(clippy::arithmetic_side_effects, clippy::indexing_slicing)
)]

pub mod achievements;
pub mod challenge_progress;
pub mod profile;
pub mod quests;
pub mod storage;
pub mod streak;

pub use achievements::{Achievement, AchievementEngine, AchievementId, speed_time_ratio};
pub use challenge_progress::{ChallengeDay, ChallengeProgress};
pub use profile::{FirstOfDay, LevelProgress, UserProfile, XPCalculator, XPComponents};
pub use quests::{
    Progress, Quest, QuestDifficulty, QuestGeneration, QuestGenerator, QuestRegistrySlot,
    QuestStatus, QuestTemplateRegistry, QuestTracker, QuestType,
};
pub use storage::{
    LockStatus, PreviousCopy, ProfileStorage, QuarantineOutcome, ReviewLogAppend, ReviewLogStorage,
};
pub use streak::{StreakChange, StreakManager};
