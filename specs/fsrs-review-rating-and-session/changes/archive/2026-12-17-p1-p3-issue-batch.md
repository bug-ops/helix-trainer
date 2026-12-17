---
aliases:
  - Arcade Ratings Use the Training Reference and the Scheduler (delta)
tags:
  - sdd
  - delta
  - learning
created: 2026-12-17
status: implemented
related:
  - "[[fsrs-review-rating-and-session/spec]]"
  - "[[constitution]]"
---

# Delta: Arcade Ratings Use the Training Reference and the Scheduler

> [!info] Change
> **Issues**: #698. Merged into [[fsrs-review-rating-and-session/spec]] on 2026-12-17.

## ADDED

None.

## MODIFIED

### FR-005

**Old:** THE training path (completing a scenario) SHALL rate each command against `ReferenceTime = optimal_count x PER_ACTION_BUDGET` ... and the `0.8 x average duration` reference is removed.

**New:** EVERY scenario path (training completion, arcade completion, and the failure recorded for an unfinished arcade scenario at game over) SHALL rate each distinct command once against `ReferenceTime = optimal_count x PER_ACTION_BUDGET`, through the `Scheduler`. An unfinished scenario is one left unsolved when the run ends by lives or session time-up; only the commands performed are rated, so one left with none records nothing. No reference is derived from a time limit or from the measured duration.

### FR-008

**Old:** WHEN a review or training answer changes a command's mastery level THE SYSTEM SHALL return the changes as typed levels, in a deterministic order.

**New:** WHEN a review, training or arcade answer changes a command's mastery level THE SYSTEM SHALL return the changes as typed levels, in a deterministic order (first occurrence), and every path SHALL report them to the player.

## REMOVED

None.


## Deviations

- #698 (implemented in ea5dbd0): the failure record covers only the scenario left unsolved at run end; a timeout with lives left records none (follow-up #740).
