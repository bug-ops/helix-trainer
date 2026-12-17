---
aliases:
  - Daily Checkpoints and a Persisted First-of-Day Bonus (delta)
tags:
  - sdd
  - delta
  - gamification
created: 2026-12-17
status: draft
related:
  - "[[local-day-boundary-for-daily-rules/spec]]"
  - "[[constitution]]"
---

# Delta: Daily Checkpoints and a Persisted First-of-Day Bonus

> [!info] Change
> **Issues**: #713, #699 (and a consequence of #698). Open delta of [[local-day-boundary-for-daily-rules/spec]]; applied to it and archived at spec sync.

## ADDED

### FR-011

THE training first-of-day XP bonus SHALL be granted once per `PlayerDay`, to the first training completion of that day. The day of the last grant is persisted as `last_training_bonus_day` (optional `YYYY-MM-DD`; absent means never granted). It only moves forward (FR-003), the FR-003 load clamp applies to it, and a restart neither grants it again nor suppresses it on a new day. Arcade completions neither earn nor consume it.

**Priority**: must

### FR-012

A daily checkpoint SHALL, only while the profile is writable, evaluate the streak (with its notifications) and then refresh the daily quests. At a training or arcade completion it runs BEFORE the quest event of that completion. A second checkpoint on the same day changes nothing and shows no notification.

**Priority**: must

### Note on the repeat penalty

Arcade completions now count in the scenario history `attempts_today` and `perfect_count` ([[arcade-gamification-session-fixes/changes/p1-p3-issue-batch]]), so they change the next training XP for that scenario (repeat penalty, mastery factor). This is intended (user decision 2026-12-17).

### Acceptance criteria

```
GIVEN a 7-day streak and an app left running across local midnight
WHEN the player completes a scenario on the new day
THEN the streak is 8, and a later restart on that day neither breaks nor extends it

GIVEN the training bonus was granted today
WHEN the app is restarted and another training scenario is completed
THEN no first-of-day bonus is shown
```

## MODIFIED

### FR-008

**Old:** THE rollover SHALL be evaluated at the checkpoints where the UTC rule is evaluated today (startup, profile ready, mode selection, scenario completion, quest refresh); no new timer is introduced.

**New:** THE rollover SHALL be evaluated at these checkpoints: profile ready, quest registry ready (or failed to load), mode-selection entry, training completion and arcade completion; no new timer is introduced. Every checkpoint runs FR-012, and `last_activity` moves forward at each one, so a session kept open over midnight keeps or extends the streak exactly as a restart at that moment would.

## REMOVED

None.


## Deviations

None yet.
