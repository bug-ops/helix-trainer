---
aliases:
  - Arcade Ratings Use the Training Reference and the Scheduler (delta)
tags:
  - sdd
  - delta
  - learning
created: 2026-12-17
status: draft
related:
  - "[[fsrs-review-rating-and-session/spec]]"
  - "[[constitution]]"
---

# Delta: Arcade Ratings Use the Training Reference and the Scheduler

> [!info] Change
> **Issues**: #698. Open delta of [[fsrs-review-rating-and-session/spec]]; applied to it and archived at spec sync.

## ADDED

None.

## MODIFIED

### FR-005

**Old:** THE training path (completing a scenario) SHALL rate each command against `ReferenceTime = optimal_count x PER_ACTION_BUDGET` ... and the `0.8 x average duration` reference is removed.

**New:** EVERY scenario path (training completion, arcade completion, and the failure recorded for an unfinished arcade scenario at game over) SHALL rate each distinct command once against `ReferenceTime = optimal_count x PER_ACTION_BUDGET`, through the `Scheduler`. No reference is derived from a time limit or from the measured duration.

### FR-008

**Old:** WHEN a review or training answer changes a command's mastery level THE SYSTEM SHALL return the changes as typed levels, in a deterministic order.

**New:** WHEN a review, training or arcade answer changes a command's mastery level THE SYSTEM SHALL return the changes as typed levels, in a deterministic order (first occurrence), and every path SHALL report them to the player.

## REMOVED

None.


## Deviations

None yet.
