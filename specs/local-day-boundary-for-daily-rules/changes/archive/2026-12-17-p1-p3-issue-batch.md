---
aliases:
  - Daily Checkpoints and a Persisted First-of-Day Bonus (delta)
tags:
  - sdd
  - delta
  - gamification
created: 2026-12-17
status: implemented
related:
  - "[[local-day-boundary-for-daily-rules/spec]]"
  - "[[constitution]]"
---

# Delta: Daily Checkpoints and a Persisted First-of-Day Bonus

> [!info] Change
> **Issues**: #713, #699 (and a consequence of #698). Merged into [[local-day-boundary-for-daily-rules/spec]] on 2026-12-17.

## ADDED

### FR-011

THE training first-of-day XP bonus SHALL be granted once per `PlayerDay`, to the first training completion of that day. The day of the last grant is persisted as `last_training_bonus_day` (optional `YYYY-MM-DD`; absent means never granted). It only moves forward (FR-003), the FR-003 load clamp applies to it, and a restart neither grants it again nor suppresses it on a new day. Arcade completions neither earn nor consume it.

**Priority**: must

### FR-012

A daily checkpoint SHALL, only while the profile is writable, evaluate the streak gap (freeze or break, with their notifications), move `last_activity`, apply FR-013 to a completed but uncounted day, and then refresh the daily quests. A checkpoint never counts a day on which no quest was completed. At a training or arcade completion it runs BEFORE the quest event of that completion. A second checkpoint on the same day changes nothing and shows no notification.

**Priority**: must

### FR-013

THE streak SHALL grow only for a `PlayerDay` with at least one completed quest, exactly once per day, at the moment the quest completes, and streak achievements are checked when a day is credited. Launch, mode selection and a scenario completion that completes no quest never increment it. The last counted day is persisted as `last_streak_day` (optional `YYYY-MM-DD`; absent means none counted); it only moves forward (FR-003) and the FR-003 load clamp applies to it. BEFORE a quest refresh clears completed quests, the day they belong to is counted if it has not been (profiles written by earlier versions).

**Priority**: must

### Note on the repeat penalty

Arcade completions now count in the scenario history `attempts_today` and `perfect_count` ([[arcade-gamification-session-fixes/changes/archive/2026-12-17-p1-p3-issue-batch]]), so they change the next training XP for that scenario (repeat penalty, mastery factor). This is intended (user decision 2026-12-17).

### Acceptance criteria

```
GIVEN a 7-day streak and an app left running across local midnight
WHEN the player completes a quest on the new day
THEN the streak is 8 at once, and a second quest or a restart on that day does not change it

GIVEN a 7-day streak whose last activity was yesterday
WHEN the app is launched, a mode is selected and a scenario completes no quest
THEN the streak stays 7

GIVEN a profile from an earlier version with a completed quest from yesterday that was never counted
WHEN the first checkpoint of today runs
THEN that day is counted once before the quests are refreshed

GIVEN the training bonus was granted today
WHEN the app is restarted and another training scenario is completed
THEN no first-of-day bonus is shown
```

## MODIFIED

### FR-004

**Old:** A gap of 0 or less counts as the same day (the streak continues unchanged, the freeze is not consumed), a gap of 1 extends the streak, a larger gap follows the existing freeze and break rules.

**New:** A gap of 0 or less counts as the same day (the streak continues unchanged, the freeze is not consumed), a gap of 1 keeps the streak unchanged (growth is FR-013 only), a larger gap follows the existing freeze and break rules.

### Acceptance criterion "activity at 23:00 local and 09:00 local the following day" (section 3)

**Old:** THEN the gap is 1 day and the streak extends by one.

**New:** THEN the gap is 1 day and the streak is kept; it extends by one when a quest completes on that day.

### FR-008

**Old:** THE rollover SHALL be evaluated at the checkpoints where the UTC rule is evaluated today (startup, profile ready, mode selection, scenario completion, quest refresh); no new timer is introduced.

**New:** THE rollover SHALL be evaluated at these checkpoints: profile ready, quest registry ready (or failed to load), mode-selection entry, training completion, arcade completion and the first quest event of a new day (in `apply_quest_event`); no new timer is introduced. Every checkpoint runs FR-012, and `last_activity` moves forward at each one, so a session kept open over midnight keeps or breaks the streak exactly as a restart at that moment would.

## REMOVED

None.


## Deviations

- #713 (architect-approved): the daily checkpoint also runs in `apply_quest_event` on the first quest event of a new day; FR-008 lists it.
- Streak achievements are checked when a quest day is credited (af07a98); FR-013 states it.
- Known limitation, predating this batch: the streak gap is measured from `last_activity`, so daily launches without a completed quest never break the streak (follow-up #739).
