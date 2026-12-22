---
aliases:
  - Streak Gap Measured From the Last Streak Day (delta)
tags:
  - sdd
  - delta
  - gamification
created: 2026-12-21
status: implemented
related:
  - "[[local-day-boundary-for-daily-rules/spec]]"
  - "[[constitution]]"
---

# Delta: Streak Gap Measured From the Last Streak Day

> [!info] Change
> **Issues**: #739. Merged into [[local-day-boundary-for-daily-rules/spec]] on 2026-12-22.

## MODIFIED

### FR-004

**Old**: "THE streak gap SHALL be the number of local player days between the last activity day and today." and "The last activity day never moves backward."

**New**: THE streak gap SHALL be the number of local player days between `last_streak_day` and today. Gap rules are otherwise unchanged (0 or less: same day; 1: kept; larger: freeze or break). `last_activity` still moves forward at each checkpoint and never backward, but no longer decides the gap (except FR-014). In the acceptance criteria of section 3, "last activity" as the origin of the gap reads "last streak day".

**Priority**: must

### FR-008

**Old**: "... and `last_activity` moves forward at each one, so a session kept open over midnight keeps or breaks the streak exactly as a restart at that moment would".

**New**: A session kept open over midnight keeps or breaks the streak exactly as a restart at that moment would; launching or visiting a menu never extends the life of a streak. The streak gap SHALL be evaluated before a day is credited (FR-013), including at the first quest event of a new day.

**Priority**: must

## ADDED

### FR-014

UPGRADE: WHEN a profile with a non-zero streak has no `last_streak_day` before an evaluation THE SYSTEM SHALL set it to `min(day of last_activity, today - 1)` (using `last_activity` as stored, before it moves; a later day counted by FR-013 in the same checkpoint wins) and evaluate the gap from it. An upgrade therefore never breaks a streak that the previous rule would keep, and today can still be counted. With a zero streak nothing is seeded.

**Priority**: must

### FR-015

WHEN a streak freeze covers a gap THE SYSTEM SHALL move `last_streak_day` to `today - 1` without growing the streak, so the freeze is consumed once for that lapse and a later checkpoint does not break the streak it just protected. A further day without a completed quest is a new gap.

**Priority**: must

## Acceptance criteria

```
GIVEN a streak of 5, last streak day D, no freeze
WHEN  the trainer is launched on D+1 and D+2 and no quest completes
THEN  the streak is 5 on D+1 and broken on D+2

GIVEN a streak of 5, last streak day D, a freeze held
WHEN  the first checkpoint of D+2 runs, then the app restarts that day
THEN  the freeze is consumed once and the streak stays 5; a quest completed on D+2 makes it 6

GIVEN a profile with streak 5, no last_streak_day, last activity yesterday or today
WHEN  the first checkpoint after the upgrade runs
THEN  the streak is 5 and a quest completed today makes it 6
```

> [!warning] Breaking change (CHANGELOG)
> A profile that already stores a `last_streak_day` two or more days old, kept alive only by daily launches, breaks (or consumes its freeze) at the first checkpoint after upgrade.
