---
aliases:
  - One Completion Record for Training and Arcade (delta)
tags:
  - sdd
  - delta
  - gamification
  - minigame
created: 2026-12-17
status: draft
related:
  - "[[arcade-gamification-session-fixes/spec]]"
  - "[[constitution]]"
---

# Delta: One Completion Record for Training and Arcade

> [!info] Change
> **Issues**: #698. Open delta of [[arcade-gamification-session-fixes/spec]]; applied to it and archived at spec sync.

## ADDED

### FR-038

THE SYSTEM SHALL derive one completion record from the scenario, the recorded actions and the duration, and SHALL apply it in both training and arcade mode through one service in this order: scenario history, XP, profile completion counters, speed and difficulty statistics, `commands_executed`, FSRS ([[fsrs-review-rating-and-session/changes/p1-p3-issue-batch]]), achievements (after all counters).

**Priority**: must

### FR-039

A completion SHALL be "perfect" WHEN its score equals the maximum points, so the scenario's action tolerance counts in both modes. Scenario history, achievements and profile counters read the same typed quality (`Perfect` or `Imperfect`).

**Priority**: must

### FR-040

Arcade completions SHALL, as training completions do, add to `commands_executed`, raise mastery level-up notifications and write scenario history (`attempts`, `attempts_today`, `perfect_count`). Arcade XP stays the arcade value, unscaled by history; training XP stays the history-scaled base. User decision 2026-12-17: the resulting effect on the next training XP of that scenario is intended.

**Priority**: must

### FR-041

THE SYSTEM SHALL NOT backfill profiles written by earlier versions with arcade completions that were never recorded.

**Priority**: must

### Acceptance criteria

```
GIVEN a scenario with tolerance above zero
WHEN it is solved in arcade within tolerance
THEN it counts as perfect, as the same keys do in training

GIVEN an arcade completion that raises a command's mastery level
THEN a mastery notification is shown and commands_executed grows by the action count
```

## MODIFIED

None.

## REMOVED

None.

> [!note]
> The FSRS-failure record of FR-001 (an unfinished scenario at game over) goes through the same scheduler path as completions, rated as a failure.

## Deviations

- #703 (architect-approved): `MasteryLevel::name` is kept, as the `ProgressionTier` trait requires it; the mastery notification carries the typed `MasteryLevel`.
