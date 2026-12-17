//! Day-boundary bookkeeping: the streak, then the daily quests.
//!
//! The one place that reacts to a new player day, run when the profile and the quest
//! registry arrive, on entering mode selection and before a completion's quest events.

use super::AppState;
use crate::gamification::{QuestGenerator, StreakChange, StreakManager, UserProfile};
use crate::time::Moment;
use crate::ui::notification::{Notification, NotificationType, WARNING_NOTIFICATION_DURATION};

/// Evaluate the streak and then refresh the daily quests for the day of `now`.
///
/// Does nothing while the profile is not writable. A second run on the same day changes
/// nothing visible and raises no notification.
///
/// # Examples
///
/// ```
/// use helix_trainer::gamification::{ProfileStorage, UserProfile};
/// use helix_trainer::learning::PerformanceTracker;
/// use helix_trainer::time::{Moment, Timestamp, Zone};
/// use helix_trainer::ui::AppState;
/// use helix_trainer::ui::state::run_daily_checkpoint;
///
/// let storage = ProfileStorage::with_path(std::env::temp_dir().join("doc-profile.json"));
/// let mut state = AppState::new(vec![], UserProfile::new(), storage, PerformanceTracker::new());
/// run_daily_checkpoint(&mut state, Moment::new(Timestamp::now(), Zone::UTC));
/// ```
pub fn run_daily_checkpoint(state: &mut AppState, now: Moment) {
    if !state.progress.persistence().is_writable() {
        return;
    }
    evaluate_streak(state, now);
    refresh_daily_quests_if_due(state, now);
}

fn evaluate_streak(state: &mut AppState, now: Moment) {
    let change = StreakManager::update_streak(&mut state.progress.profile, now);
    tracing::debug!("Streak status: {:?}", change);
    let notification = match change {
        StreakChange::Protected => NotificationType::StreakFreezeUsed,
        StreakChange::Broken {
            was_streak,
            freeze_could_not_cover_gap,
        } if was_streak > 0 => NotificationType::StreakBroken {
            was_streak,
            freeze_could_not_cover_gap,
        },
        _ => return,
    };
    state.ui.notifications.push(Notification::new(notification));
}

/// Whether `now` is on a later day than the last quest refresh; a refresh stamped on a
/// later day (a clock or zone moved backward) still counts as today.
fn should_refresh_quests(profile: &UserProfile, now: &Moment) -> bool {
    now.day() > now.day_of(profile.last_quest_refresh())
}

/// Regenerate the daily quests when a new day began or none exist.
///
/// Waits while the quest registry is still loading. A registry that is unavailable or
/// lacks templates leaves quest slots empty and raises one warning, never a panic.
fn refresh_daily_quests_if_due(state: &mut AppState, now: Moment) {
    if !should_refresh_quests(&state.progress.profile, &now)
        && !state.progress.profile.daily_quests().is_empty()
    {
        return;
    }
    let Some(registry) = state.progress.quest_registry.resolved() else {
        tracing::debug!("Daily quest refresh deferred until the quest registry loads");
        return;
    };

    tracing::info!("Refreshing daily quests for new day");
    state.progress.profile.reset_daily_quests(now.instant());
    let generation = QuestGenerator::generate_quests(&state.progress.profile, &registry, now.day());
    state.progress.profile.set_daily_quests(generation.quests);
    if generation.unfilled_slots > 0 {
        tracing::warn!(
            unfilled = generation.unfilled_slots,
            "Quest templates missing; daily quests incomplete"
        );
        state.ui.notifications.push(Notification::with_duration(
            NotificationType::QuestTemplatesMissing,
            WARNING_NOTIFICATION_DURATION,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::{Clock, FakeClock};

    /// #660: quests refresh at the player's local midnight (UTC+9: not at 09:00 local).
    #[test]
    fn quests_refresh_at_local_midnight_east_of_utc() {
        let clock = FakeClock::at_offset("2026-01-14T23:00:00Z", 9); // 08:00 local the 15th
        let mut profile = UserProfile::new_at(clock.now());
        profile.set_last_quest_refresh(clock.now());

        clock.advance(std::time::Duration::from_mins(90)); // 09:30 local, the next UTC date
        assert!(!should_refresh_quests(&profile, &clock.moment()));

        clock.advance(std::time::Duration::from_hours(15)); // 00:30 local the 16th
        assert!(should_refresh_quests(&profile, &clock.moment()));
    }

    /// FR-007: east, west, east on one real day refreshes at most once.
    #[test]
    fn quests_do_not_refresh_again_when_the_zone_moves_west() {
        let clock = FakeClock::at_offset("2026-01-15T20:00:00Z", 9); // the 16th, local
        let mut profile = UserProfile::new_at(clock.now());
        profile.set_last_quest_refresh(clock.now());
        clock.set_utc_offset_hours(-8); // the 15th, local

        assert!(!should_refresh_quests(&profile, &clock.moment()));
    }

    #[test]
    fn a_second_checkpoint_on_the_same_day_notifies_nothing() {
        let clock = FakeClock::at("2026-01-10T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.set_current_streak(3);
        let mut state = AppState::new(
            vec![],
            profile,
            crate::gamification::ProfileStorage::for_test(),
            crate::learning::PerformanceTracker::new(),
        );
        state.progress.mark_profile_loaded();
        clock.advance_days(5);

        run_daily_checkpoint(&mut state, clock.moment());
        let after_first = state.ui.notifications.visible().count();
        run_daily_checkpoint(&mut state, clock.moment());

        assert_eq!(after_first, 1, "the broken streak is reported once");
        assert_eq!(state.ui.notifications.visible().count(), 1);
    }

    #[test]
    fn a_new_day_replaces_the_quests_and_the_same_day_keeps_them() {
        let clock = FakeClock::at("2026-01-10T12:00:00Z");
        let mut profile = UserProfile::new_at(clock.now());
        profile.set_daily_quests(vec![crate::testing::rewarded_quest("yesterday")]);
        let mut state = AppState::new(
            vec![],
            profile,
            crate::gamification::ProfileStorage::for_test(),
            crate::learning::PerformanceTracker::new(),
        );
        state.progress.mark_profile_loaded();
        let registry = crate::gamification::QuestTemplateRegistry::from_embedded("en").unwrap();
        state.progress.quest_registry =
            crate::gamification::QuestRegistrySlot::Ready(std::sync::Arc::new(registry));
        let quest_ids = |state: &AppState| -> Vec<String> {
            let quests = state.progress.profile.daily_quests();
            quests.iter().map(|q| q.id.as_str().to_owned()).collect()
        };

        run_daily_checkpoint(&mut state, clock.moment());
        assert_eq!(quest_ids(&state), ["yesterday"]);

        clock.advance_days(1);
        run_daily_checkpoint(&mut state, clock.moment());
        let ids = quest_ids(&state);
        assert!(
            !ids.is_empty() && !ids.contains(&"yesterday".to_owned()),
            "{ids:?}"
        );
    }
}
