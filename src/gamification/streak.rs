//! Streak tracking and management

use super::{GamificationError, Result, UserProfile};
use crate::constants::{
    MILESTONE_7_DAY_XP, MILESTONE_30_DAY_XP, MILESTONE_90_DAY_XP, MILESTONE_365_DAY_XP,
    STREAK_FREEZE_MAX_GAP_DAYS, STREAK_MILESTONE_MONTH, STREAK_MILESTONE_QUARTER,
    STREAK_MILESTONE_WEEK, STREAK_MILESTONE_YEAR,
};
use crate::time::{Moment, PlayerDay};

/// Streak change event
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreakChange {
    /// Streak continued (same day activity)
    Continued,
    /// A completed quest day was counted
    Incremented {
        /// Streak length after the increment.
        new_streak: u32,
    },
    /// Streak broken (missed day)
    ///
    /// `freeze_could_not_cover_gap` is true exactly when a freeze was held
    /// but the gap exceeded [`STREAK_FREEZE_MAX_GAP_DAYS`] (so the freeze
    /// was left unconsumed, held for next time); false for every other
    /// break reason (no freeze held, or a non-positive/backwards-clock
    /// gap). Only meaningful when `was_streak > 0` - callers only surface
    /// this reason when there was an actual streak at stake.
    Broken {
        /// Streak length before it was reset.
        was_streak: u32,
        /// Whether a held freeze was too short for the gap.
        freeze_could_not_cover_gap: bool,
    },
    /// Streak protected by freeze
    Protected,
}

/// Manages daily practice streaks
pub struct StreakManager;

impl StreakManager {
    /// Count `day` into the streak; a day counts once, and only forward.
    ///
    /// Call it when a quest completes: a day without a completed quest never counts.
    /// Returns the new streak length, or `None` when the day was already counted.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{StreakManager, UserProfile};
    /// # let now = helix_trainer::time::Moment::new(helix_trainer::time::Timestamp::UNIX_EPOCH, helix_trainer::time::Zone::UTC);
    ///
    /// let mut profile = UserProfile::new();
    /// assert_eq!(StreakManager::record_quest_day(&mut profile, now.day()), Some(1));
    /// assert_eq!(StreakManager::record_quest_day(&mut profile, now.day()), None);
    /// ```
    pub fn record_quest_day(profile: &mut UserProfile, day: PlayerDay) -> Option<u32> {
        if profile
            .last_streak_day
            .is_some_and(|counted| counted >= day)
        {
            return None;
        }
        profile.last_streak_day = Some(day);
        profile.current_streak = profile.current_streak.saturating_add(1);
        profile.longest_streak = profile.longest_streak.max(profile.current_streak);
        Some(profile.current_streak)
    }

    /// Evaluate the gap since the last streak day, and move the last activity to `now`
    ///
    /// The gap counts the local days since the last day counted into the streak, so launches
    /// and menu visits never extend the life of a streak. A profile with a streak but no such
    /// day (written by an earlier version) is first given the day of its last activity, at
    /// latest yesterday.
    ///
    /// The streak never grows by a launch alone: the only growth here is counting the day of
    /// completed quests that [`Self::record_quest_day`] has not seen yet (profiles written by
    /// earlier versions), before the gap is evaluated and before a refresh clears them.
    /// - Same or next day: the streak is kept
    /// - Missed day(s) within [`STREAK_FREEZE_MAX_GAP_DAYS`]: Break streak, or use
    ///   freeze if available and the prior streak was non-zero; a used freeze moves the last
    ///   streak day to yesterday, so one lapse consumes one freeze
    /// - Missed day(s) beyond [`STREAK_FREEZE_MAX_GAP_DAYS`]: Break streak, even if
    ///   a freeze is available - it only protects a brief lapse (e.g. a
    ///   Friday-to-Monday weekend gap), not an arbitrary absence
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{StreakChange, StreakManager, UserProfile};
    /// use helix_trainer::time::Timestamp;
    ///
    /// let today: Timestamp = "2026-01-15T12:00:00Z".parse().unwrap();
    /// let mut profile = UserProfile::new_at(today);
    /// profile.set_current_streak(5);
    ///
    /// let tomorrow = helix_trainer::time::Moment::new(today.plus_days(1), helix_trainer::time::Zone::UTC);
    /// assert_eq!(StreakManager::update_streak(&mut profile, tomorrow), StreakChange::Continued);
    /// assert_eq!(profile.current_streak(), 5);
    /// ```
    pub fn update_streak(profile: &mut UserProfile, now: Moment) -> StreakChange {
        let today = now.day();
        let yesterday = today.plus_days(-1);
        // Reads `last_activity` before it moves below
        let upgrade_seed = (profile.current_streak > 0 && profile.last_streak_day.is_none())
            .then(|| now.day_of(profile.last_activity).min(yesterday));
        let counted = if profile.completed_quests_today().next().is_some() {
            let quest_day = now.day_of(profile.last_quest_refresh);
            Self::record_quest_day(profile, quest_day)
        } else {
            None
        };
        let kept = counted.map_or(StreakChange::Continued, |new_streak| {
            StreakChange::Incremented { new_streak }
        });
        // A quest day counted just above wins over the seed when it is later
        profile.last_streak_day = profile.last_streak_day.max(upgrade_seed);
        // Without a last streak day the streak is zero: there is no gap to judge
        let days_since_streak_day = profile
            .last_streak_day
            .map_or(0, |day| today.days_since(day));

        // A gap of at most one day, or a clock/zone moved backward, keeps the streak
        let change = if days_since_streak_day <= 1 {
            kept
        } else {
            let was_streak = profile.current_streak;
            let freeze_available_before = profile.streak_freeze_available;

            if Self::try_consume_freeze(profile, days_since_streak_day) {
                profile.last_streak_day = profile.last_streak_day.max(Some(yesterday));
                StreakChange::Protected
            } else {
                // Break streak (no-op if already 0 - nothing was there to protect)
                profile.current_streak = 0;
                StreakChange::Broken {
                    was_streak,
                    freeze_could_not_cover_gap: freeze_available_before
                        && days_since_streak_day > STREAK_FREEZE_MAX_GAP_DAYS,
                }
            }
        };

        // The last activity never moves backward
        profile.last_activity = profile.last_activity.max(now.instant());
        change
    }

    /// Use streak freeze manually to cover a gap of `days_since_active` days
    ///
    /// Applies the same coverage policy as the freeze branch of
    /// [`Self::update_streak`]: the freeze only protects a non-zero streak
    /// across a gap in `2..=STREAK_FREEZE_MAX_GAP_DAYS`. Fails loud rather
    /// than silently no-oping when the gap is out of that range - the
    /// freeze is left untouched (held for next time), consistent with
    /// `update_streak`.
    ///
    /// # Errors
    ///
    /// Returns an error if no freeze is available, if there is no active
    /// streak to protect, or if `days_since_active` falls outside the
    /// coverable range.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{StreakManager, UserProfile};
    ///
    /// let mut profile = UserProfile::new();
    /// profile.set_current_streak(5);
    /// StreakManager::grant_freeze(&mut profile);
    ///
    /// // A 2-day gap is within the freeze's coverage.
    /// StreakManager::use_freeze(&mut profile, 2).unwrap();
    /// assert!(!profile.streak_freeze_available());
    /// ```
    pub fn use_freeze(profile: &mut UserProfile, days_since_active: i64) -> Result<()> {
        if !profile.streak_freeze_available {
            return Err(GamificationError::StreakFreezeUnavailable);
        }

        if profile.current_streak == 0 {
            return Err(GamificationError::StreakFreezeNothingToProtect);
        }

        Self::try_consume_freeze(profile, days_since_active).ok_or(
            GamificationError::StreakFreezeGapOutOfRange {
                days_since_active,
                max_gap_days: STREAK_FREEZE_MAX_GAP_DAYS,
            },
        )
    }

    /// Try to consume a streak freeze to cover a gap of
    /// `days_since_streak_day` days.
    ///
    /// Shared coverage policy for [`Self::update_streak`] and
    /// [`Self::use_freeze`]: the freeze only applies to a non-zero streak
    /// across a gap in `2..=STREAK_FREEZE_MAX_GAP_DAYS` (a brief lapse, not
    /// an arbitrary absence). The lower bound also rejects a negative gap
    /// from a backwards clock/NTP correction, which would otherwise satisfy
    /// a `<=`-only upper bound. Returns `true` and consumes the freeze if it
    /// applied; otherwise leaves the freeze untouched and returns `false`.
    fn try_consume_freeze(profile: &mut UserProfile, days_since_streak_day: i64) -> bool {
        if profile.current_streak > 0
            && profile.streak_freeze_available
            && (2..=STREAK_FREEZE_MAX_GAP_DAYS).contains(&days_since_streak_day)
        {
            profile.streak_freeze_available = false;
            true
        } else {
            false
        }
    }

    /// Grant streak freeze (earned by completing all of today's daily quests)
    pub fn grant_freeze(profile: &mut UserProfile) {
        profile.streak_freeze_available = true;
    }

    /// Check if user should be granted a freeze
    ///
    /// Eligible once every quest generated for today has been completed, and no
    /// freeze is currently held. A profile with no quests generated yet is never
    /// eligible.
    pub fn check_freeze_eligibility(profile: &UserProfile) -> bool {
        !profile.streak_freeze_available
            && !profile.daily_quests.is_empty()
            && profile.completed_quests_today().count() >= profile.daily_quests.len()
    }

    /// Check if streak milestone reached
    pub fn milestone_reached(streak: u32) -> Option<u32> {
        match streak {
            s if s == STREAK_MILESTONE_WEEK => Some(s),
            s if s == STREAK_MILESTONE_MONTH => Some(s),
            s if s == STREAK_MILESTONE_QUARTER => Some(s),
            s if s == STREAK_MILESTONE_YEAR => Some(s),
            _ => None,
        }
    }

    /// Calculate XP bonus for streak milestone
    pub fn milestone_xp_bonus(streak: u32) -> u64 {
        match streak {
            s if s == STREAK_MILESTONE_WEEK => MILESTONE_7_DAY_XP,
            s if s == STREAK_MILESTONE_MONTH => MILESTONE_30_DAY_XP,
            s if s == STREAK_MILESTONE_QUARTER => MILESTONE_90_DAY_XP,
            s if s == STREAK_MILESTONE_YEAR => MILESTONE_365_DAY_XP,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{ncmd, qid};
    use crate::time::{Clock, FakeClock};
    use std::assert_matches;

    #[test]
    fn test_streak_same_day_continues() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 5;

        let change = StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(change, StreakChange::Continued);
        assert_eq!(profile.current_streak, 5);
    }

    /// #660: two sessions on one local evening are one day apart in no zone.
    #[test]
    fn one_local_evening_west_of_utc_is_the_same_day() {
        let clock = FakeClock::at_offset("2026-01-15T23:30:00Z", -8); // 15:30 local
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 2;
        profile
            .daily_quests
            .push(crate::testing::rewarded_quest("done"));

        clock.advance(std::time::Duration::from_hours(1)); // 16:30 local, next UTC date
        let change = StreakManager::update_streak(&mut profile, clock.moment());

        assert_eq!(change, StreakChange::Incremented { new_streak: 3 });
        clock.advance(std::time::Duration::from_mins(1));
        assert_eq!(
            StreakManager::update_streak(&mut profile, clock.moment()),
            StreakChange::Continued
        );
    }

    #[test]
    fn late_evening_to_next_morning_west_of_utc_is_one_day() {
        let clock = FakeClock::at_offset("2026-01-16T07:00:00Z", -8); // 23:00 local the 15th
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 2;
        profile
            .daily_quests
            .push(crate::testing::rewarded_quest("done"));

        clock.advance(std::time::Duration::from_hours(10)); // 09:00 local the 16th
        let change = StreakManager::update_streak(&mut profile, clock.moment());

        assert_eq!(change, StreakChange::Incremented { new_streak: 3 });
    }

    /// FR-007: a zone change that moves local today before the last activity keeps the streak.
    #[test]
    fn a_backward_zone_change_keeps_the_streak() {
        let clock = FakeClock::at_offset("2026-01-15T20:00:00Z", 9); // the 16th, local
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 4;
        profile.streak_freeze_available = true;
        profile.last_streak_day = Some(clock.player_day());
        clock.set_utc_offset_hours(-8); // the 15th, local

        let change = StreakManager::update_streak(&mut profile, clock.moment());

        assert_eq!(change, StreakChange::Continued);
        assert_eq!(profile.current_streak, 4);
        assert!(profile.streak_freeze_available);
    }

    #[test]
    fn test_streak_increments_next_day() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 5;
        profile
            .daily_quests
            .push(crate::testing::rewarded_quest("test_quest"));
        clock.advance_days(1);

        let change = StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(change, StreakChange::Incremented { new_streak: 6 });
        assert_eq!(profile.current_streak, 6);
    }

    #[test]
    fn test_streak_saturates_at_u32_max() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = u32::MAX;
        profile
            .daily_quests
            .push(crate::testing::rewarded_quest("test_quest"));
        clock.advance_days(1);

        StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(profile.current_streak, u32::MAX);
    }

    #[test]
    fn test_streak_doesnt_increment_without_quest() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 5;
        clock.advance_days(1);
        // No quest completed

        let change = StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(change, StreakChange::Continued);
        assert_eq!(profile.current_streak, 5);
    }

    #[test]
    fn a_quest_day_counts_once_and_only_forward() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        let first = clock.player_day();
        clock.advance_days(1);
        let second = clock.player_day();

        assert_eq!(
            StreakManager::record_quest_day(&mut profile, second),
            Some(1)
        );
        assert_eq!(StreakManager::record_quest_day(&mut profile, second), None);
        assert_eq!(StreakManager::record_quest_day(&mut profile, first), None);
        assert_eq!(profile.current_streak, 1);
    }

    #[test]
    fn an_uncounted_quest_day_is_counted_before_a_long_gap_breaks_the_streak() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 5;
        profile
            .daily_quests
            .push(crate::testing::rewarded_quest("done"));
        clock.advance_days(10);

        let change = StreakManager::update_streak(&mut profile, clock.moment());

        assert_eq!(
            change,
            StreakChange::Broken {
                was_streak: 6,
                freeze_could_not_cover_gap: false
            }
        );
    }

    #[test]
    fn test_streak_breaks_when_missed() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 10;
        clock.advance_days(2);

        let change = StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(
            change,
            StreakChange::Broken {
                was_streak: 10,
                freeze_could_not_cover_gap: false
            }
        );
        assert_eq!(profile.current_streak, 0);
    }

    #[test]
    fn test_streak_freeze_protects() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 10;
        profile.streak_freeze_available = true;
        clock.advance_days(2);

        let change = StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(change, StreakChange::Protected);
        assert_eq!(profile.current_streak, 10); // Streak preserved
        assert!(!profile.streak_freeze_available); // Freeze consumed
    }

    /// Regression test for #325: a streak freeze must not protect a gap longer
    /// than [`STREAK_FREEZE_MAX_GAP_DAYS`] - it should break normally, and the
    /// freeze must remain available since it wasn't actually usable here.
    #[test]
    fn test_streak_freeze_does_not_cover_long_gap() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 10;
        profile.streak_freeze_available = true;
        clock.advance_days(STREAK_FREEZE_MAX_GAP_DAYS + 1);

        let change = StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(
            change,
            StreakChange::Broken {
                was_streak: 10,
                freeze_could_not_cover_gap: true
            }
        );
        assert_eq!(profile.current_streak, 0);
        assert!(
            profile.streak_freeze_available,
            "freeze must not be consumed when the gap exceeds the coverage cap"
        );
    }

    /// Boundary case: a gap of exactly `STREAK_FREEZE_MAX_GAP_DAYS` must still be
    /// covered by the freeze (the cap is inclusive, per the `..=` range in
    /// `update_streak`).
    #[test]
    fn test_streak_freeze_protects_at_max_gap_boundary() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 10;
        profile.streak_freeze_available = true;
        clock.advance_days(STREAK_FREEZE_MAX_GAP_DAYS);

        let change = StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(change, StreakChange::Protected);
        assert_eq!(profile.current_streak, 10);
        assert!(!profile.streak_freeze_available);
    }

    /// A gap beyond the cap with no freeze held must behave exactly as it did
    /// before this fix (freeze-unavailable path was never gap-length-gated).
    #[test]
    fn test_streak_breaks_beyond_cap_without_freeze() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 10;
        profile.streak_freeze_available = false;
        clock.advance_days(STREAK_FREEZE_MAX_GAP_DAYS + 1);

        let change = StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(
            change,
            StreakChange::Broken {
                was_streak: 10,
                freeze_could_not_cover_gap: false
            }
        );
        assert_eq!(profile.current_streak, 0);
    }

    /// A gap beyond the cap with `current_streak` already 0: the #319 zero-streak
    /// guard and the new gap-length guard must not conflict - freeze stays held
    /// (nothing to protect either way) and the streak stays 0.
    #[test]
    fn test_streak_freeze_untouched_beyond_cap_when_streak_already_zero() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 0;
        profile.streak_freeze_available = true;
        profile.last_streak_day = Some(clock.player_day());
        clock.advance_days(STREAK_FREEZE_MAX_GAP_DAYS + 1);

        let change = StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(
            change,
            StreakChange::Broken {
                was_streak: 0,
                freeze_could_not_cover_gap: true
            }
        );
        assert_eq!(profile.current_streak, 0);
        assert!(
            profile.streak_freeze_available,
            "freeze must not be consumed when there was no streak to protect"
        );
    }

    /// Regression test for a backwards-clock edge case: a negative
    /// `days_since_active` (e.g. an NTP correction moving the clock backwards)
    /// must not be treated as a coverable gap - the lower bound of the freeze
    /// window guards against a bare `<=` upper-bound check silently consuming
    /// the freeze and returning `Protected` for a gap that never happened.
    /// `freeze_could_not_cover_gap` must also be `false` here: the user was
    /// never actually "away longer than the freeze covers" - a negative gap
    /// isn't a long gap at all, so the notification copy for that case
    /// would be misleading if this were `true`.
    #[test]
    fn test_streak_freeze_not_consumed_on_negative_gap() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 10;
        profile.streak_freeze_available = true;
        // Simulate a backwards clock: last_activity is after `now`.
        let last_activity = clock.now().plus_days(1);
        profile.last_activity = last_activity;
        profile.last_streak_day = Some(clock.day_of(last_activity));

        let change = StreakManager::update_streak(&mut profile, clock.moment());

        // FR-004 (#660): a negative gap counts as the same day.
        assert_eq!(change, StreakChange::Continued);
        assert_eq!(profile.current_streak, 10);
        assert!(
            profile.streak_freeze_available,
            "freeze must not be consumed on a negative (backwards-clock) gap"
        );
        assert_eq!(
            profile.last_activity, last_activity,
            "the last activity never moves backward"
        );
    }

    /// Regression test for #319: a streak freeze must not be consumed (nor
    /// `StreakChange::Protected` returned) when `current_streak` is already 0 - there
    /// is nothing to protect, so this should behave like an ordinary (no-op) break.
    #[test]
    fn test_streak_freeze_not_consumed_when_streak_already_zero() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 0;
        profile.streak_freeze_available = true;
        profile.last_streak_day = Some(clock.player_day());
        clock.advance_days(2);

        let change = StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(
            change,
            StreakChange::Broken {
                was_streak: 0,
                freeze_could_not_cover_gap: false
            }
        );
        assert_eq!(profile.current_streak, 0);
        assert!(
            profile.streak_freeze_available,
            "freeze must not be consumed when there was no streak to protect"
        );
    }

    #[test]
    fn test_longest_streak_updates() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 5;
        profile.longest_streak = 5;
        profile
            .daily_quests
            .push(crate::testing::rewarded_quest("test"));
        clock.advance_days(1);

        StreakManager::update_streak(&mut profile, clock.moment());
        assert_eq!(profile.longest_streak, 6);
    }

    #[test]
    fn test_use_freeze_manually() {
        let mut profile = UserProfile::new();
        profile.current_streak = 10;
        profile.streak_freeze_available = true;

        let result = StreakManager::use_freeze(&mut profile, 2);
        assert!(result.is_ok());
        assert!(!profile.streak_freeze_available);

        // Try again - should fail, no freeze available
        let result = StreakManager::use_freeze(&mut profile, 2);
        assert!(result.is_err());
    }

    /// `use_freeze` must reject an out-of-range gap the same way
    /// `update_streak` does - the freeze is left unconsumed (an `Err` is
    /// returned) rather than silently no-oping or panicking.
    #[test]
    fn test_use_freeze_rejects_gap_beyond_cap() {
        let mut profile = UserProfile::new();
        profile.current_streak = 10;
        profile.streak_freeze_available = true;

        let result = StreakManager::use_freeze(&mut profile, STREAK_FREEZE_MAX_GAP_DAYS + 1);
        assert_matches!(
            result,
            Err(GamificationError::StreakFreezeGapOutOfRange { .. })
        );
        assert!(
            profile.streak_freeze_available,
            "freeze must remain held when the gap exceeds the coverage cap"
        );
    }

    /// Regression test for #346 follow-up (N1): with no active streak, the
    /// gap is irrelevant - a gap that would otherwise be in range must still
    /// be rejected, and with a distinct error from `StreakFreezeGapOutOfRange`
    /// so the failure reason doesn't misname an in-range gap as the cause.
    #[test]
    fn test_use_freeze_rejects_zero_streak_with_distinct_reason() {
        let mut profile = UserProfile::new();
        profile.current_streak = 0;
        profile.streak_freeze_available = true;

        let result = StreakManager::use_freeze(&mut profile, 2);
        assert_matches!(result, Err(GamificationError::StreakFreezeNothingToProtect));
        assert!(
            profile.streak_freeze_available,
            "freeze must remain held when there is no streak to protect"
        );
    }

    /// `use_freeze` and `update_streak` must agree at the exact boundary
    /// `STREAK_FREEZE_MAX_GAP_DAYS` (the cap is inclusive), mirroring
    /// `test_streak_freeze_protects_at_max_gap_boundary` for `update_streak`.
    #[test]
    fn test_use_freeze_accepts_gap_at_max_boundary() {
        let mut profile = UserProfile::new();
        profile.current_streak = 10;
        profile.streak_freeze_available = true;

        let result = StreakManager::use_freeze(&mut profile, STREAK_FREEZE_MAX_GAP_DAYS);
        assert!(result.is_ok());
        assert!(!profile.streak_freeze_available);
    }

    #[test]
    fn test_grant_freeze() {
        let mut profile = UserProfile::new();
        assert!(!profile.streak_freeze_available);

        StreakManager::grant_freeze(&mut profile);
        assert!(profile.streak_freeze_available);
    }

    #[test]
    fn test_freeze_eligibility() {
        use crate::gamification::{Quest, QuestDifficulty, QuestType};

        let mut profile = UserProfile::new();

        // Not eligible - no quests generated for today
        assert!(!StreakManager::check_freeze_eligibility(&profile));

        for i in 0..3 {
            profile.daily_quests.push(Quest::new(
                qid(&format!("quest_{i}")),
                QuestType::CommandPractice {
                    command: ncmd("x"),
                    progress: crate::testing::progress(1, 0),
                },
                QuestDifficulty::Easy,
            ));
        }

        // Not eligible - quests generated but none completed yet
        assert!(!StreakManager::check_freeze_eligibility(&profile));

        // Not eligible - already has freeze, even if all quests are completed
        profile.streak_freeze_available = true;
        for i in 0..3 {
            assert!(profile.complete_quest(&qid(&format!("quest_{i}"))));
        }
        assert!(!StreakManager::check_freeze_eligibility(&profile));

        // Eligible - all of today's quests completed, no freeze held
        profile.streak_freeze_available = false;
        assert!(StreakManager::check_freeze_eligibility(&profile));
    }

    #[test]
    fn test_milestone_detection() {
        assert_eq!(StreakManager::milestone_reached(7), Some(7));
        assert_eq!(StreakManager::milestone_reached(30), Some(30));
        assert_eq!(StreakManager::milestone_reached(90), Some(90));
        assert_eq!(StreakManager::milestone_reached(365), Some(365));
        assert_eq!(StreakManager::milestone_reached(15), None);
    }

    #[test]
    fn test_milestone_xp_bonus() {
        assert_eq!(StreakManager::milestone_xp_bonus(7), 50);
        assert_eq!(StreakManager::milestone_xp_bonus(30), 200);
        assert_eq!(StreakManager::milestone_xp_bonus(90), 500);
        assert_eq!(StreakManager::milestone_xp_bonus(365), 2000);
        assert_eq!(StreakManager::milestone_xp_bonus(15), 0);
    }

    /// A streak of 5 whose last counted day is the clock's current day.
    fn counted_today(clock: &FakeClock) -> UserProfile {
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 5;
        profile.last_streak_day = Some(clock.player_day());
        profile
    }

    /// #739: launches alone never extend the life of a streak.
    #[test]
    fn daily_launches_without_a_quest_break_the_streak() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = counted_today(&clock);

        clock.advance_days(1);
        assert_eq!(
            StreakManager::update_streak(&mut profile, clock.moment()),
            StreakChange::Continued
        );
        assert_eq!(profile.current_streak, 5);

        clock.advance_days(1);
        assert_eq!(
            StreakManager::update_streak(&mut profile, clock.moment()),
            StreakChange::Broken {
                was_streak: 5,
                freeze_could_not_cover_gap: false
            }
        );
        assert_eq!(profile.current_streak, 0);
    }

    /// FR-015: one freeze covers one lapse, however often the day is evaluated.
    #[test]
    fn a_consumed_freeze_bridges_the_gap_up_to_yesterday() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = counted_today(&clock);
        profile.streak_freeze_available = true;
        clock.advance_days(2);
        let today = clock.player_day();

        assert_eq!(
            StreakManager::update_streak(&mut profile, clock.moment()),
            StreakChange::Protected
        );
        assert_eq!(profile.last_streak_day, Some(today.plus_days(-1)));
        assert_eq!(
            StreakManager::update_streak(&mut profile, clock.moment()),
            StreakChange::Continued
        );
        assert_eq!(profile.current_streak, 5);
        assert_eq!(
            StreakManager::record_quest_day(&mut profile, today),
            Some(6)
        );
    }

    /// FR-015: a further day without a completed quest is a new gap.
    #[test]
    fn a_day_after_a_bridged_gap_without_a_quest_breaks_the_streak() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = counted_today(&clock);
        profile.streak_freeze_available = true;
        clock.advance_days(2);
        StreakManager::update_streak(&mut profile, clock.moment());
        clock.advance_days(1);

        assert_eq!(
            StreakManager::update_streak(&mut profile, clock.moment()),
            StreakChange::Broken {
                was_streak: 5,
                freeze_could_not_cover_gap: false
            }
        );
    }

    /// FR-014: a profile without `last_streak_day` keeps its streak on upgrade.
    #[test]
    fn an_upgraded_profile_keeps_the_streak_and_can_count_today() {
        for days_since_last_activity in [0, 1] {
            let clock = FakeClock::at("2026-01-15T12:00:00Z");
            let mut profile = UserProfile::new_at(clock.now());
            profile.current_streak = 5;
            clock.advance_days(days_since_last_activity);
            let today = clock.player_day();

            assert_eq!(
                StreakManager::update_streak(&mut profile, clock.moment()),
                StreakChange::Continued
            );
            assert_eq!(profile.last_streak_day, Some(today.plus_days(-1)));
            assert_eq!(
                StreakManager::record_quest_day(&mut profile, today),
                Some(6)
            );
        }
    }

    /// FR-014: a quest day counted in the same checkpoint wins over an older seed.
    #[test]
    fn an_upgraded_profile_counts_the_uncounted_quest_day() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.current_streak = 5;
        profile
            .daily_quests
            .push(crate::testing::rewarded_quest("done"));
        let quest_day = clock.player_day();
        clock.advance_days(1);

        assert_eq!(
            StreakManager::update_streak(&mut profile, clock.moment()),
            StreakChange::Incremented { new_streak: 6 }
        );
        assert_eq!(profile.last_streak_day, Some(quest_day));
    }

    /// FR-014: with no streak there is nothing to protect, so no day is made up.
    #[test]
    fn a_zero_streak_is_not_given_a_last_streak_day() {
        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        clock.advance_days(1);

        StreakManager::update_streak(&mut profile, clock.moment());

        assert_eq!(profile.last_streak_day, None);
    }
}
