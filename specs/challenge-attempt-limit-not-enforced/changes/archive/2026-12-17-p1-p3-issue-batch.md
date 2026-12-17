---
aliases:
  - A Run Ends When the Scenario Lineup Is Exhausted (delta)
tags:
  - sdd
  - delta
  - minigame
created: 2026-12-17
status: implemented
related:
  - "[[challenge-attempt-limit-not-enforced/spec]]"
  - "[[constitution]]"
---

# Delta: A Run Ends When the Scenario Lineup Is Exhausted

> [!info] Change
> **Issues**: #724. Merged into [[challenge-attempt-limit-not-enforced/spec]] on 2026-12-17.

## ADDED

### FR-012

WHEN the last scenario of a mini-game lineup is left (completed, or timed out with lives remaining) THE SYSTEM SHALL end the run at once with the reason `LineupExhausted`: there is no current scenario, no timer keeps running and no further life is lost. This covers 10 completed scenarios, 9 completed plus one timeout, and an empty adaptive refill. Lineup exhaustion is never reported as an error.

**Priority**: must

### FR-013

THE reason a run ended SHALL be a closed type `RunEnd { OutOfLives, SessionTimeUp, LineupExhausted }`. The end screen is titled "CHALLENGE COMPLETE" for `LineupExhausted` in Daily Challenge mode and "GAME OVER" otherwise, and shows the completed and failed scenario counts.

**Priority**: must

### FR-014

WHEN a run ends by lineup exhaustion THE SYSTEM SHALL run the game-over bookkeeping exactly once (FR-004, FR-005): the last solved scenario stays recorded once, as a success, is never recorded again as a failure, and the challenge result is recorded once against today.

**Priority**: must

### Acceptance criteria

```
GIVEN a Daily Challenge on its 10th scenario
WHEN the player solves it and waits
THEN the CHALLENGE COMPLETE screen is shown at once
  AND no life is lost afterwards and the result is recorded once

GIVEN a Daily Challenge with 9 solved scenarios and lives remaining
WHEN the 10th scenario times out
THEN the run ends as CHALLENGE COMPLETE with 9 completed and 1 failed
```

## MODIFIED

### FR-004

**Old:** WHEN a Daily Challenge session ends for any reason (out-of-lives game over, all-scenarios-completed, or mid-session abandon back to menu / quit) THE SYSTEM SHALL call `ChallengeProgress::record_result` ... exactly once per session.

**New:** the same, where "all-scenarios-completed" is the `LineupExhausted` end of FR-012.

## REMOVED

None.


## Deviations

- #726 (architect-approved): mini-game sessions take the application's monotonic clock through a crate-private `with_clock`; production behavior is unchanged.
- A scenario timed out with lives left records no FSRS failure (follow-up #740).
