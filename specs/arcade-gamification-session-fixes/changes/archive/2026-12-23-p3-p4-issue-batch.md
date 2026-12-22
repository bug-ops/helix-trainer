---
aliases:
  - Counted gg, Streak Freeze, Time Remainder, Pools and Metric Types (delta)
tags:
  - sdd
  - delta
  - gamification
created: 2026-12-22
status: implemented
related:
  - "[[arcade-gamification-session-fixes/spec]]"
  - "[[constitution]]"
---

# Delta: Counted gg, Streak Freeze, Time Remainder, Pools and Metric Types (delta)

> [!info] Change
> Merged into [[arcade-gamification-session-fixes/spec]] on 2026-12-23 (P3-P4 issue batch). The behavior reference is `hx` 25.07.1 with an empty configuration; tests assert text and selection.

## ADDED

### FR-053 (#765)

`StreakManager::use_freeze`, `GamificationError` and `gamification::Result` SHALL be removed: they have no production caller and `use_freeze` spends a freeze without saving the streak. The automatic freeze in `update_streak` is unchanged.

**Priority**: must

### FR-054 (#677)

THE sub-minute remainder of time-invested quests SHALL persist in `profile.json` as whole seconds, with a serde default of 0 for older profiles, and be clamped below 60 on load.

**Priority**: must

### FR-055 (#637)

Quest progress notices SHALL take their text from the localized quest description used by the quest screen. The second English formatter is removed.

**Priority**: must

### FR-056 (#636)

THE Arcade and Survival lineups SHALL hand out shared scenarios from a pool (`ScenarioPool`) with no deep clone per selection. Order and selection rules are unchanged; an empty pool yields no scenario.

**Priority**: should

### FR-057 (#675)

Metric constructors (`PerformancePoint::new`, `PerformanceTier::from_metrics`, `ScoreCalculator::calculate`) SHALL take distinct types for time ratio and efficiency, so swapped arguments do not compile. `Efficiency` is clamped to 0..=1 and maps NaN to 0. No scoring rule changes.

**Priority**: should

## MODIFIED

### FR-043 (#721)

**Old**: "Exception: a counted `gg` (`2gg`) is the goto-line command `2G`, indistinguishable from a typed `2G`, and SHALL NOT advance the `gg` quest. This applies to practice-quest matching only; FSRS card ids, `commands_used_today` and `Exploration` quests keep their current command form."

**New**: A counted `gg` advances the `gg` quest like every other counted form. Its FSRS card id is `gg` (no longer `G`) and `commands_used_today` records `2gg`. Existing `G` cards are not migrated. A typed `2G` is unchanged.

### FR-007 (#765)

**Old**: the freeze-cap policy is "shared identically between `update_streak` and `use_freeze` (`try_consume_freeze`)".

**New**: `update_streak` is the only freeze consumer; the cap rule is unchanged. The `use_freeze` mentions in section 6, the data model and the agent boundaries are obsolete.

## REMOVED

`StreakManager::use_freeze`, its tests and its error variants (FR-053).

## Deviations

- #636: building the pool still clones each scenario once per run.
- #675: `PerformancePoint` still exposes `time_ratio` and `efficiency` as public `f64` fields (#803).
