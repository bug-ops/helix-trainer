---
aliases:
  - Local Day Boundary
  - PlayerDay
  - Local midnight rollover
tags:
  - sdd
  - spec
  - gamification
  - time
  - status/implemented
created: 2026-11-13
status: implemented
related:
  - "[[constitution]]"
  - "[[arcade-gamification-session-fixes/spec]]"
  - "[[challenge-attempt-limit-not-enforced/spec]]"
  - "[[MOC-specs]]"
---

# Feature: Daily Quests, Streaks and the Daily Challenge Roll Over at Local Midnight

> [!info] Metadata
> **Issue**: #660 (P3; labels `bug`, `gamification`)
> **Status**: Implemented (#660, PR #678).
> **Depth**: Lightweight spec with a recorded decision.
> **Decision (2026-11-13, user)**: the day boundary is the player's LOCAL midnight, for quests, streaks, the daily challenge and scenario history alike.

## 1. Overview

### Problem Statement

Every "daily" rule is computed on the UTC calendar date: `Clock::today()` returns the UTC date, the quest refresh compares the UTC dates of `now` and `last_quest_refresh`, streaks diff the UTC dates of two instants, and the daily challenge and scenario history roll over on the UTC date. For a player at UTC-8 the day ends at 16:00 local time; two sessions on one local evening (15:30 and 16:30) can count as two streak days, while 23:00 and 09:00 the next local day can be zero days apart. At UTC+9 the reset happens at 09:00. No package stated which midnight was meant, and `NaiveDate` records no zone.

### Goal

A "day" is one calendar date in the player's local time zone, recorded in the type system, and every daily rule uses it with one forward-only comparison.

### Out of Scope

- A per-profile time-zone setting or a UI to choose a day boundary (the OS zone is used)
- A timer that fires at midnight while the app idles (rollover is applied at the checkpoints of FR-008)
- Instants: every persisted timestamp stays a UTC `DateTime` (review log, `last_quest_refresh`, attempt times)
- Changing streak-freeze rules other than the day arithmetic they sit on

## 2. Functional Requirements

| ID | Requirement | Priority |
|----|------------|----------|
| FR-001 | THE SYSTEM SHALL define the player's day as a newtype `PlayerDay` over a calendar date in the local time zone. `Clock` provides `player_day()`; the system clock derives it from the local zone, the fake clock from a fixed offset (default UTC) so tests control the zone. Quest, streak, challenge and scenario-history code takes `PlayerDay`, never `NaiveDate` or `date_naive()` of a UTC instant | must |
| FR-002 | EVERY day-rollover check SHALL be `today > stored` on `PlayerDay` (strictly later): the quest refresh (`should_refresh_quests`), the daily challenge counter reset, and the scenario-history daily rollover. A reset happens only when today is strictly after the stored day | must |
| FR-003 | A stored day equal to or after today SHALL count as today (no reset), and a stored day only ever moves forward (`max(stored, today)`); a clock or zone moved backward never rewinds it. EXCEPTION on load: a stored day later than `today + 2` days (2 days is the widest honest zone-change gap, UTC+14 to UTC-12) is not credible and SHALL be clamped to today; a stored day within `today + 2` stays forward-only. This bounds a clock that ran far ahead and was then corrected | must |
| FR-010 | A stored `last_quest_refresh` later than the current time SHALL never be rewound, including when the quest list is empty (the refresh path must not write an earlier instant over a later one); the FR-003 clamp is the only way a later stored day is reduced | must |
| FR-004 | THE streak gap SHALL be the number of local player days between `last_streak_day` (FR-013) and today. A gap of 0 or less counts as the same day (the streak continues unchanged, the freeze is not consumed), a gap of 1 keeps the streak unchanged (growth is FR-013 only), a larger gap follows the existing freeze and break rules (`STREAK_FREEZE_MAX_GAP_DAYS`). `last_activity` still moves forward at each checkpoint and never backward, but does not decide the gap (except FR-014). This replaces the "negative gap lower-bounded at 2 days" row of [[arcade-gamification-session-fixes/spec]] | must |
| FR-005 | PERSISTED instants stay UTC and are converted to a `PlayerDay` at read time with the zone in effect then. The `profile.json` wire format does not change (dates remain `YYYY-MM-DD` strings, instants remain RFC 3339 UTC) | must |
| FR-006 | UPGRADE: dates stored by the previous version (UTC calendar dates) SHALL be read as local days without migration. Consequences, accepted and stated in the CHANGELOG breaking note: west of UTC, a player who used today's challenge attempts in the evening finds them locked through the following local day, once; east of UTC, the reset comes up to the offset's hours earlier, once | must |
| FR-007 | TIME-ZONE CHANGE (travel, DST rule change, manual change) SHALL be safe: moving west cannot reset anything again that was already reset for the same stored day (FR-003); moving east and back (east, west, east) produces at most one reset per real day; a backward change keeps the streak (FR-004). A daylight-saving transition is not special: the day is derived from the local date, so a 23-hour or 25-hour day is one day | must |
| FR-008 | THE rollover SHALL be evaluated at these checkpoints: profile ready, quest registry ready (or failed to load), mode-selection entry, training completion, arcade completion and the first quest event of a new day (in `apply_quest_event`); no new timer is introduced. Every checkpoint runs FR-012, and `last_activity` moves forward at each one. A session kept open over midnight keeps or breaks the streak exactly as a restart at that moment would; launching or visiting a menu never extends the life of a streak. The gap SHALL be evaluated before a day is credited (FR-013), including at the first quest event of a new day | must |
| FR-009 | WHEN the OS time zone cannot be determined THE SYSTEM SHALL behave as UTC (the previous behavior); this is the platform behavior of the date-time library and needs no error path | should |

## 3. Acceptance Criteria

```
GIVEN a fake clock at UTC-8 and a streak whose last streak day is today, counted at 15:30 local
WHEN  the next activity happens at 16:30 local the same day (00:30 UTC next date)
THEN  the gap is 0 days, the streak is unchanged (it was 2 UTC days apart before)
```
```
GIVEN a fake clock at UTC-8, activity at 23:00 local and the next at 09:00 local the following day
THEN  the gap is 1 day and the streak is kept; it extends by one when a quest completes that day
```
```
GIVEN a fake clock at UTC+9 and quests refreshed at 08:00 local
WHEN  the time is 09:30 local the same day (00:30 UTC)
THEN  the quests are NOT refreshed (they were at 09:00 local under the UTC rule)
```
```
GIVEN the stored challenge day equals tomorrow's local date (written by the previous version west of UTC)
WHEN  the challenge is attempted today
THEN  the stored day is treated as today, attempts are not reset, and the stored day does not move backward
```
```
GIVEN the clock ran ahead by 10 days, a day was stored, and the clock is then corrected
WHEN  the profile loads
THEN  the stored day (later than today + 2) is clamped to today and daily rules work again the same day
```
```
GIVEN a stored day of today + 1 (zone change west) or today + 2
WHEN  the profile loads
THEN  it is kept and nothing resets
```
```
GIVEN a stored last_quest_refresh later than now and an empty quest list
WHEN  the quest refresh check runs
THEN  last_quest_refresh is not moved to an earlier instant
```
```
GIVEN a zone sequence east, west, east on one real day
THEN  the quests, the challenge counters and the scenario-history daily bucket reset exactly once
```
```
GIVEN a zone change that moves local today before last_activity
WHEN  an activity is recorded
THEN  the streak is kept, the freeze is not consumed and last_activity does not move backward
```
```
GIVEN a day with a DST transition (23 or 25 hours)
THEN  activity on that date and the next date is a gap of exactly 1 day
```

## 4. Edge Cases

| Scenario | Expected Behavior |
|----------|-------------------|
| Activity exactly at local 00:00:00 | Belongs to the new day |
| First launch (nothing stored) | Today is the stored day; no reset or streak gap computed |
| Stored date unparseable | Existing load policy of [[challenge-attempt-limit-not-enforced/spec]] (lenient deserializer) is unchanged |
| Persisted `last_quest_refresh` instant | Converted with `player_day()`; compared per FR-002 |
| Review-event log timestamps | Unchanged (UTC instants) |

## 5. Success Criteria

| ID | Metric | Target |
|----|--------|--------|
| SC-001 | Fake-clock tests at UTC-8 and UTC+9 for quests, streak, challenge and scenario history (the cases of section 3) | Pass |
| SC-002 | Upgrade fixtures: stored UTC dates read as local days, including the future-day case | Pass |
| SC-003 | East-west-east toggle yields exactly one reset; backward zone change keeps the streak | Pass |
| SC-006 | Tests for the today + 2 clamp boundary (today + 2 kept, today + 3 clamped) and for FR-010 with an empty quest list | Pass |
| SC-004 | `rg "date_naive\\(\\)" src/` outside `time.rs` and the clock implementations | 0 matches |
| SC-005 | CHANGELOG carries a breaking-change note for FR-006 | Present |

## 6. Agent Boundaries

### Always (without asking)

- Compare days only through `PlayerDay` and `today > stored`
- Cover every rule with a fake clock at a negative and a positive offset

### Ask First

- Adding a configurable day boundary (for example a 04:00 rollover) or a stored time-zone setting

### Never

- Rewind a stored day or `last_activity` (the FR-003 load clamp of an implausible future day is the only exception)
- Migrate or rewrite stored dates on upgrade (FR-006)

## 7. Daily Checkpoints, Streak Days and the First-of-Day Bonus (#713, #699, 2026-12-17)

### FR-011

THE training first-of-day XP bonus SHALL be granted once per `PlayerDay`, to the first training completion of that day. The day of the last grant is persisted as `last_training_bonus_day` (optional `YYYY-MM-DD`; absent means never granted). It only moves forward (FR-003), the FR-003 load clamp applies to it, and a restart neither grants it again nor suppresses it on a new day. Arcade completions neither earn nor consume it.

**Priority**: must

### FR-012

A daily checkpoint SHALL, only while the profile is writable, evaluate the streak gap (freeze or break, with their notifications), move `last_activity`, apply FR-013 to a completed but uncounted day, and then refresh the daily quests. A checkpoint never counts a day on which no quest was completed. At a training or arcade completion it runs BEFORE the quest event of that completion. A second checkpoint on the same day changes nothing and shows no notification.

**Priority**: must

### FR-013

THE streak SHALL grow only for a `PlayerDay` with at least one completed quest, exactly once per day, at the moment the quest completes, and streak achievements are checked when a day is credited. Launch, mode selection and a scenario completion that completes no quest never increment it. The last counted day is persisted as `last_streak_day` (optional `YYYY-MM-DD`; absent means none counted); it only moves forward (FR-003) and the FR-003 load clamp applies to it. BEFORE a quest refresh clears completed quests, the day they belong to is counted if it has not been (profiles written by earlier versions).

**Priority**: must

### FR-014

UPGRADE: WHEN a profile with a non-zero streak has no `last_streak_day` before an evaluation THE SYSTEM SHALL set it to `min(day of last_activity, today - 1)` (using `last_activity` as stored, before it moves; a later day counted by FR-013 in the same checkpoint wins) and evaluate the gap from it. An upgrade therefore never breaks a streak that the previous rule would keep, and today can still be counted. With a zero streak nothing is seeded.

**Priority**: must

### FR-015

WHEN a streak freeze covers a gap THE SYSTEM SHALL move `last_streak_day` to `today - 1` without growing the streak, so the freeze is consumed once for that lapse and a later checkpoint does not break the streak it just protected. A further day without a completed quest is a new gap.

**Priority**: must

### Acceptance criteria of FR-014 and FR-015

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

### Note on the repeat penalty

Arcade completions now count in the scenario history `attempts_today` and `perfect_count` ([[arcade-gamification-session-fixes/spec]]), so they change the next training XP for that scenario (repeat penalty, mastery factor). This is intended (user decision 2026-12-17).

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

## 8. See Also

- [[constitution]] - project principles
- [[arcade-gamification-session-fixes/spec]] - streak and freeze rules this package amends (FR-007, negative-gap row)
- [[challenge-attempt-limit-not-enforced/spec]] - daily challenge attempts
- [[MOC-specs]] - all specifications
