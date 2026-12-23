//! Achievement system and tracking

use std::collections::HashMap;
use std::time::Duration;

use crate::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::config::Difficulty;
use crate::helix::registry::{Category, normal_registry};
use crate::ids::CommandId;
use crate::learning::{MasteryLevel, PerformanceTracker};

use super::UserProfile;

/// Ratio of elapsed time to a scenario's base per-difficulty time budget, clamped to
/// `[0.0, 1.0]`. Missing difficulty metadata defaults to [`Difficulty::Beginner`].
///
/// This is the single definition of "speed" behind `SpeedDemon`/`Speedrunner`/`Flash`,
/// shared by both the arcade and Training-mode completion paths so a scenario counts
/// as a speed run the same way regardless of which mode it was played in. Deliberately
/// uses the base per-difficulty budget rather than arcade's level-scaled
/// [`DifficultyController`](crate::minigame::DifficultyController) budget, since
/// Training mode has no adaptive-difficulty state to scale from.
///
/// # Examples
///
/// ```
/// use helix_trainer::config::Difficulty;
/// use helix_trainer::gamification::speed_time_ratio;
/// use std::time::Duration;
///
/// // Beginner budget is 10s; 4s elapsed is 40% of it.
/// let ratio = speed_time_ratio(Duration::from_secs(4), Some(Difficulty::Beginner));
/// assert!((ratio - 0.4).abs() < f64::EPSILON);
/// ```
pub fn speed_time_ratio(elapsed: Duration, difficulty: Option<Difficulty>) -> f64 {
    let budget = difficulty.unwrap_or(Difficulty::Beginner).base_time_limit();
    (elapsed.as_secs_f64() / budget.as_secs_f64()).clamp(0.0, 1.0)
}

/// Fewest tracked commands a category needs, so that `Specialist` stays harder to
/// earn than `MasterOneCommand`.
const SPECIALIST_MIN_COMMANDS: usize = 2;

/// Unique achievement identifiers
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AchievementId {
    // Streak achievements
    /// Seven consecutive practice days.
    Streak7Days,
    /// Thirty consecutive practice days.
    Streak30Days,
    /// Ninety consecutive practice days.
    Streak90Days,
    /// A full year of consecutive practice days.
    Streak365Days,

    // Mastery achievements
    /// First scenario completed with a perfect rating.
    FirstPerfect,
    /// Ten perfect completions.
    Perfect10,
    /// One hundred perfect completions.
    Perfect100,
    /// One command reaches mastery.
    MasterOneCommand,
    /// Ten commands reach mastery.
    MasterTenCommands,

    // Speed achievements
    /// A scenario finished in under half of its time budget.
    SpeedDemon,
    /// Ten speed runs completed.
    Speedrunner,
    /// A scenario finished in under a quarter of its time budget.
    Flash,

    // Exploration achievements
    /// Twenty distinct commands used.
    JackOfAllTrades,
    /// Every practiced command of one command category mastered, at least two of them.
    Specialist,
    /// Scenarios completed in every difficulty.
    Polyglot,

    // Milestone achievements
    /// One hundred scenarios completed.
    Centurion,
    /// Five hundred scenarios completed.
    Veteran,
    /// One thousand scenarios completed.
    Legend,
}

/// An achievement and its unlock state; display text lives in the locale files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Achievement {
    /// Stable identifier of the achievement.
    pub id: AchievementId,
    /// When it was unlocked; `None` while locked.
    pub unlocked_at: Option<Timestamp>,
}

impl Achievement {
    /// Create a locked achievement
    pub fn new(id: AchievementId) -> Self {
        Self {
            id,
            unlocked_at: None,
        }
    }

    /// Mark achievement as unlocked
    pub fn unlock(&mut self, now: Timestamp) {
        self.unlocked_at = Some(now);
    }

    /// Check if unlocked
    pub fn is_unlocked(&self) -> bool {
        self.unlocked_at.is_some()
    }
}

impl AchievementId {
    /// Every achievement, in declaration order, which is also the display order.
    pub const ALL: [Self; 18] = [
        Self::Streak7Days,
        Self::Streak30Days,
        Self::Streak90Days,
        Self::Streak365Days,
        Self::FirstPerfect,
        Self::Perfect10,
        Self::Perfect100,
        Self::MasterOneCommand,
        Self::MasterTenCommands,
        Self::SpeedDemon,
        Self::Speedrunner,
        Self::Flash,
        Self::JackOfAllTrades,
        Self::Specialist,
        Self::Polyglot,
        Self::Centurion,
        Self::Veteran,
        Self::Legend,
    ];

    /// Every achievement in the order unlocks are reported: highest tier first within a group.
    const UNLOCK_ORDER: [Self; 18] = [
        Self::Streak365Days,
        Self::Streak90Days,
        Self::Streak30Days,
        Self::Streak7Days,
        Self::Perfect100,
        Self::Perfect10,
        Self::FirstPerfect,
        Self::MasterTenCommands,
        Self::MasterOneCommand,
        Self::Specialist,
        Self::Speedrunner,
        Self::SpeedDemon,
        Self::Flash,
        Self::JackOfAllTrades,
        Self::Polyglot,
        Self::Legend,
        Self::Veteran,
        Self::Centurion,
    ];

    /// What unlocks this achievement; exhaustive, so a new variant cannot lack a rule.
    const fn rule(self) -> Rule {
        use Metric::{
            CommandsUsed, CurrentStreak, FlashRuns, MasteredCommands, PerfectScenarios,
            ScenariosCompleted, SpeedRuns,
        };
        use Rule::{AllDifficulties, AtLeast, CategoryMastered};

        match self {
            Self::Streak7Days => AtLeast(CurrentStreak, 7),
            Self::Streak30Days => AtLeast(CurrentStreak, 30),
            Self::Streak90Days => AtLeast(CurrentStreak, 90),
            Self::Streak365Days => AtLeast(CurrentStreak, 365),
            Self::FirstPerfect => AtLeast(PerfectScenarios, 1),
            Self::Perfect10 => AtLeast(PerfectScenarios, 10),
            Self::Perfect100 => AtLeast(PerfectScenarios, 100),
            Self::MasterOneCommand => AtLeast(MasteredCommands, 1),
            Self::MasterTenCommands => AtLeast(MasteredCommands, 10),
            Self::SpeedDemon => AtLeast(SpeedRuns, 1),
            Self::Speedrunner => AtLeast(SpeedRuns, 10),
            Self::Flash => AtLeast(FlashRuns, 1),
            Self::JackOfAllTrades => AtLeast(CommandsUsed, 20),
            Self::Specialist => CategoryMastered,
            Self::Polyglot => AllDifficulties,
            Self::Centurion => AtLeast(ScenariosCompleted, 100),
            Self::Veteran => AtLeast(ScenariosCompleted, 500),
            Self::Legend => AtLeast(ScenariosCompleted, 1000),
        }
    }
}

/// A counter an achievement threshold is measured against.
#[derive(Debug, Clone, Copy)]
enum Metric {
    CurrentStreak,
    PerfectScenarios,
    MasteredCommands,
    CommandsUsed,
    SpeedRuns,
    FlashRuns,
    ScenariosCompleted,
}

/// The unlock condition of an achievement.
#[derive(Debug, Clone, Copy)]
enum Rule {
    AtLeast(Metric, u32),
    /// At least one scenario completed at every [`Difficulty`].
    AllDifficulties,
    /// Every tracked command of some [`Category`] mastered.
    CategoryMastered,
}

/// The player's counters, read once per check.
struct Metrics {
    current_streak: u32,
    perfect_scenarios: u32,
    mastered_commands: u32,
    commands_used: u32,
    speed_runs: u32,
    flash_runs: u32,
    scenarios_completed: u32,
    all_difficulties_completed: bool,
    category_mastered: bool,
}

impl Metrics {
    fn read(profile: &UserProfile, tracker: &PerformanceTracker) -> Self {
        let commands = tracker.all_commands();
        let levels: Vec<(&CommandId, MasteryLevel)> = commands
            .iter()
            .filter_map(|&cmd| Some((cmd, tracker.performance(cmd)?.mastery_level())))
            .collect();
        let mastered = levels
            .iter()
            .filter(|(_, level)| *level == MasteryLevel::Master)
            .count();
        let saturate = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);

        Self {
            current_streak: profile.current_streak,
            perfect_scenarios: profile.perfect_scenarios,
            mastered_commands: saturate(mastered),
            commands_used: saturate(commands.len()),
            speed_runs: profile.speed_run_count,
            flash_runs: profile.flash_run_count,
            scenarios_completed: profile.scenarios_completed,
            all_difficulties_completed: Difficulty::ALL
                .iter()
                .all(|d| profile.difficulties_completed.contains(d)),
            category_mastered: any_category_mastered(&levels),
        }
    }

    const fn satisfies(&self, rule: Rule) -> bool {
        match rule {
            Rule::AtLeast(metric, threshold) => self.value(metric) >= threshold,
            Rule::AllDifficulties => self.all_difficulties_completed,
            Rule::CategoryMastered => self.category_mastered,
        }
    }

    const fn value(&self, metric: Metric) -> u32 {
        match metric {
            Metric::CurrentStreak => self.current_streak,
            Metric::PerfectScenarios => self.perfect_scenarios,
            Metric::MasteredCommands => self.mastered_commands,
            Metric::CommandsUsed => self.commands_used,
            Metric::SpeedRuns => self.speed_runs,
            Metric::FlashRuns => self.flash_runs,
            Metric::ScenariosCompleted => self.scenarios_completed,
        }
    }
}

/// Whether some registry category has at least [`SPECIALIST_MIN_COMMANDS`] tracked
/// commands, all of them mastered. A card without a registry entry has no category.
fn any_category_mastered(levels: &[(&CommandId, MasteryLevel)]) -> bool {
    let registry = normal_registry();
    let mut categories: HashMap<Category, (usize, bool)> = HashMap::new();
    for &(command, level) in levels {
        let Some(metadata) = registry.metadata(command.as_str()) else {
            continue;
        };
        let (tracked, all_mastered) = categories.entry(metadata.category()).or_insert((0, true));
        *tracked = tracked.saturating_add(1);
        *all_mastered &= level == MasteryLevel::Master;
    }
    categories
        .values()
        .any(|&(tracked, all_mastered)| all_mastered && tracked >= SPECIALIST_MIN_COMMANDS)
}

/// Achievement engine that checks conditions
pub struct AchievementEngine;

impl AchievementEngine {
    /// Check all achievement conditions and return newly unlocked achievements
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{AchievementEngine, UserProfile};
    /// use helix_trainer::learning::PerformanceTracker;
    ///
    /// let mut profile = UserProfile::new();
    /// profile.set_perfect_scenarios(1);
    ///
    /// let tracker = PerformanceTracker::new();
    /// let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
    ///
    /// // Should unlock FirstPerfect
    /// assert!(unlocked.iter().any(|id| matches!(id, helix_trainer::gamification::AchievementId::FirstPerfect)));
    /// ```
    pub fn check_achievements(
        profile: &UserProfile,
        tracker: &PerformanceTracker,
    ) -> Vec<AchievementId> {
        let metrics = Metrics::read(profile, tracker);
        AchievementId::UNLOCK_ORDER
            .into_iter()
            .filter(|id| !profile.has_achievement(id) && metrics.satisfies(id.rule()))
            .collect()
    }

    /// Check achievement conditions and unlock any newly satisfied achievements on `profile`
    ///
    /// Returns the ids that were newly unlocked by this call, for the caller to surface
    /// (e.g. as notifications).
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{AchievementEngine, UserProfile};
    /// use helix_trainer::learning::PerformanceTracker;
    ///
    /// let mut profile = UserProfile::new();
    /// profile.set_perfect_scenarios(1);
    ///
    /// let tracker = PerformanceTracker::new();
    /// let unlocked = AchievementEngine::check_and_unlock(&mut profile, &tracker);
    ///
    /// assert!(profile.has_achievement(&helix_trainer::gamification::AchievementId::FirstPerfect));
    /// assert_eq!(unlocked.len(), 1);
    /// ```
    pub fn check_and_unlock(
        profile: &mut UserProfile,
        tracker: &PerformanceTracker,
    ) -> Vec<AchievementId> {
        let newly_unlocked = Self::check_achievements(profile, tracker);
        for &id in &newly_unlocked {
            profile.unlock_achievement(id);
        }
        newly_unlocked
    }

    /// Get all possible achievements
    pub fn all_achievements() -> Vec<Achievement> {
        AchievementId::ALL
            .into_iter()
            .map(Achievement::new)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::AttemptOutcome;
    use crate::testing::cid;

    #[test]
    fn test_achievement_creation() {
        let achievement = Achievement::new(AchievementId::FirstPerfect);
        assert_eq!(achievement.id, AchievementId::FirstPerfect);
        assert!(!achievement.is_unlocked());
    }

    #[test]
    fn test_achievement_unlock() {
        let mut achievement = Achievement::new(AchievementId::FirstPerfect);
        assert!(!achievement.is_unlocked());

        achievement.unlock(Timestamp::now());
        assert!(achievement.is_unlocked());
        assert!(achievement.unlocked_at.is_some());
    }

    #[test]
    fn test_all_lists_every_variant_once_in_declaration_order() {
        // serde's unknown-variant error names every variant of the enum in backticks
        let error = serde_json::from_str::<AchievementId>("\"?\"")
            .unwrap_err()
            .to_string();
        let (_, expected) = error.split_once("expected one of ").unwrap();
        let declared: Vec<&str> = expected.split('`').skip(1).step_by(2).collect();

        let listed: Vec<String> = AchievementId::ALL
            .iter()
            .map(|id| format!("{id:?}"))
            .collect();

        assert_eq!(listed, declared);
    }

    #[test]
    fn test_streak_thresholds_unlock_exactly_at_their_value() {
        let tracker = PerformanceTracker::new();
        let mut profile = UserProfile::new();
        profile.current_streak = 364;

        assert_eq!(
            AchievementEngine::check_achievements(&profile, &tracker),
            [
                AchievementId::Streak90Days,
                AchievementId::Streak30Days,
                AchievementId::Streak7Days,
            ]
        );
    }

    #[test]
    fn test_unlocks_are_reported_group_by_group_highest_tier_first() {
        let mut tracker = PerformanceTracker::new();
        for i in 0..20 {
            tracker.record_attempt(
                &cid(&format!("cmd{i}")),
                Duration::from_secs(1),
                AttemptOutcome::Succeeded,
                Duration::from_secs(1),
            );
        }
        let mut profile = UserProfile::new();
        profile.current_streak = 365;
        profile.perfect_scenarios = 100;
        profile.speed_run_count = 10;
        profile.flash_run_count = 1;
        profile.scenarios_completed = 1000;
        profile.difficulties_completed.extend(Difficulty::ALL);

        assert_eq!(
            AchievementEngine::check_achievements(&profile, &tracker),
            [
                AchievementId::Streak365Days,
                AchievementId::Streak90Days,
                AchievementId::Streak30Days,
                AchievementId::Streak7Days,
                AchievementId::Perfect100,
                AchievementId::Perfect10,
                AchievementId::FirstPerfect,
                AchievementId::Speedrunner,
                AchievementId::SpeedDemon,
                AchievementId::Flash,
                AchievementId::JackOfAllTrades,
                AchievementId::Polyglot,
                AchievementId::Legend,
                AchievementId::Veteran,
                AchievementId::Centurion,
            ]
        );
    }

    #[test]
    fn test_unlock_order_covers_every_achievement_once() {
        assert_eq!(AchievementId::UNLOCK_ORDER.len(), AchievementId::ALL.len());
        for id in AchievementId::ALL {
            assert!(AchievementId::UNLOCK_ORDER.contains(&id), "{id:?}");
        }
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_streak_achievement_detection() {
        let tracker = PerformanceTracker::new();
        let mut profile = UserProfile::new();

        // No streak
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.is_empty());

        // 7-day streak
        profile.current_streak = 7;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::Streak7Days));

        // Don't unlock again
        profile.unlock_achievement(AchievementId::Streak7Days);
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(!unlocked.contains(&AchievementId::Streak7Days));

        // 30-day streak
        profile.current_streak = 30;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::Streak30Days));
    }

    #[test]
    fn test_perfect_scenario_achievements() {
        let tracker = PerformanceTracker::new();
        let mut profile = UserProfile::new();

        // First perfect
        profile.perfect_scenarios = 1;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::FirstPerfect));

        // 10 perfect
        profile.unlock_achievement(AchievementId::FirstPerfect);
        profile.perfect_scenarios = 10;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::Perfect10));

        // 100 perfect
        profile.unlock_achievement(AchievementId::Perfect10);
        profile.perfect_scenarios = 100;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::Perfect100));
    }

    #[test]
    fn test_milestone_achievements() {
        let tracker = PerformanceTracker::new();
        let mut profile = UserProfile::new();

        // 100 scenarios
        profile.scenarios_completed = 100;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::Centurion));

        // 500 scenarios
        profile.unlock_achievement(AchievementId::Centurion);
        profile.scenarios_completed = 500;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::Veteran));

        // 1000 scenarios
        profile.unlock_achievement(AchievementId::Veteran);
        profile.scenarios_completed = 1000;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::Legend));
    }

    /// Regression test: retroactively checking an existing profile (e.g. on load) must
    /// unlock every satisfied tier at once, not just the highest one. Previously an
    /// `else if` cascade meant a profile with `scenarios_completed = 600` unlocked only
    /// `Veteran` (>= 500) and could never also unlock `Centurion` (>= 100).
    #[test]
    fn test_milestone_achievements_unlock_all_satisfied_tiers_at_once() {
        let tracker = PerformanceTracker::new();
        let mut profile = UserProfile::new();
        profile.scenarios_completed = 600;

        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);

        assert!(unlocked.contains(&AchievementId::Centurion));
        assert!(unlocked.contains(&AchievementId::Veteran));
        assert!(!unlocked.contains(&AchievementId::Legend));
    }

    #[test]
    fn test_exploration_jack_of_all_trades() {
        let mut tracker = PerformanceTracker::new();
        let profile = UserProfile::new();

        // Use 20 different commands
        for i in 0..20 {
            let cmd = format!("cmd{i}");
            tracker.record_attempt(
                &cid(&cmd),
                std::time::Duration::from_secs(1),
                AttemptOutcome::Succeeded,
                std::time::Duration::from_secs(1),
            );
        }

        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::JackOfAllTrades));
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_check_and_unlock_marks_profile_and_returns_ids() {
        let tracker = PerformanceTracker::new();
        let mut profile = UserProfile::new();
        profile.perfect_scenarios = 1;

        let unlocked = AchievementEngine::check_and_unlock(&mut profile, &tracker);

        assert_eq!(unlocked, vec![AchievementId::FirstPerfect]);
        assert!(profile.has_achievement(&AchievementId::FirstPerfect));

        // Calling again should not re-unlock the same achievement
        let unlocked_again = AchievementEngine::check_and_unlock(&mut profile, &tracker);
        assert!(unlocked_again.is_empty());
    }

    #[test]
    fn test_speed_demon_unlocks_at_threshold_and_not_below() {
        let tracker = PerformanceTracker::new();
        let mut profile = UserProfile::new();

        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(!unlocked.contains(&AchievementId::SpeedDemon));

        profile.speed_run_count = 1;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::SpeedDemon));
    }

    #[test]
    fn test_speedrunner_unlocks_at_ten_speed_runs_and_not_below() {
        let tracker = PerformanceTracker::new();
        let mut profile = UserProfile::new();

        profile.speed_run_count = 9;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(!unlocked.contains(&AchievementId::Speedrunner));

        profile.speed_run_count = 10;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::Speedrunner));
    }

    #[test]
    fn test_flash_unlocks_at_threshold_and_not_below() {
        let tracker = PerformanceTracker::new();
        let mut profile = UserProfile::new();

        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(!unlocked.contains(&AchievementId::Flash));

        profile.flash_run_count = 1;
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::Flash));
    }

    /// A tracker with one card per `(command, mastered)` pair.
    fn tracker_with(cards: &[(&str, bool)]) -> PerformanceTracker {
        let body = cards
            .iter()
            .map(|&(command, mastered)| {
                let stability = if mastered { "40.0" } else { "10.0" };
                format!(
                    r#""{command}": {{"stability": {stability}, "difficulty": 4.0,
                    "state": "Review", "reps": 3, "lapses": 0, "attempts": 4, "successes": 4,
                    "total_time": 3000, "last_review": "2026-01-15T12:00:00Z",
                    "due": "2026-01-20T12:00:00Z", "scheduled_days": 5}}"#
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        PerformanceTracker::from_stats(serde_json::from_str(&format!("{{{body}}}")).unwrap())
    }

    fn unlocks_specialist(cards: &[(&str, bool)]) -> bool {
        AchievementEngine::check_achievements(&UserProfile::new(), &tracker_with(cards))
            .contains(&AchievementId::Specialist)
    }

    /// #735: one mastered command unlocks `MasterOneCommand` only
    #[test]
    fn one_mastered_command_does_not_unlock_specialist() {
        let unlocked = AchievementEngine::check_achievements(
            &UserProfile::new(),
            &tracker_with(&[("h", true)]),
        );

        assert_eq!(unlocked, [AchievementId::MasterOneCommand]);
    }

    #[test]
    fn specialist_needs_every_tracked_command_of_one_category_mastered() {
        // h, j, l are movement commands, d and y are not
        assert!(unlocks_specialist(&[("h", true), ("j", true)]));
        assert!(unlocks_specialist(&[
            ("h", true),
            ("j", true),
            ("d", false)
        ]));
        assert!(!unlocks_specialist(&[
            ("h", true),
            ("j", true),
            ("l", false)
        ]));
        assert!(!unlocks_specialist(&[
            ("h", true),
            ("d", true),
            ("y", true)
        ]));
    }

    /// Cards without a registry entry (`s`, `S`) belong to no category
    #[test]
    fn unregistered_cards_neither_count_nor_block_specialist() {
        assert!(!unlocks_specialist(&[("s", true), ("S", true)]));
        assert!(unlocks_specialist(&[
            ("h", true),
            ("j", true),
            ("s", false)
        ]));
    }

    #[test]
    fn test_polyglot_unlocks_only_when_all_difficulties_completed() {
        let tracker = PerformanceTracker::new();
        let mut profile = UserProfile::new();

        profile.difficulties_completed.insert(Difficulty::Beginner);
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(!unlocked.contains(&AchievementId::Polyglot));

        profile
            .difficulties_completed
            .insert(Difficulty::Intermediate);
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(!unlocked.contains(&AchievementId::Polyglot));

        profile.difficulties_completed.insert(Difficulty::Advanced);
        let unlocked = AchievementEngine::check_achievements(&profile, &tracker);
        assert!(unlocked.contains(&AchievementId::Polyglot));
    }
}
