---
aliases:
  - An Arcade Timeout Is a Failed Review (delta)
tags:
  - sdd
  - delta
  - learning
created: 2026-12-21
status: implemented
related:
  - "[[fsrs-review-rating-and-session/spec]]"
  - "[[constitution]]"
---

# Delta: An Arcade Timeout Is a Failed Review

> [!info] Change
> **Issues**: #740 (user decision 2026-12-21). Merged into [[fsrs-review-rating-and-session/spec]] on 2026-12-22.

## MODIFIED

### FR-005

**Old**: "... (training completion, arcade completion, and the failure recorded for an unfinished arcade scenario) ... An unfinished scenario is one left unsolved when the run ends by lives or session time-up; ..."

**New**: An unfinished scenario is one whose time limit expires (with or without lives left), or one left unsolved when the run ends. A timeout with lives left SHALL be recorded as a failed review when it happens. Each scenario attempt is rated AT MOST once: a scenario already rated at its timeout is not rated again when the run ends (session time-up during the failure transition, leaving the run, lineup exhaustion, last life). Only the commands performed are rated, so an attempt with none records nothing. The rest of FR-005 is unchanged.

**Priority**: must

## Acceptance criteria

```
GIVEN an arcade run with 2 lives and a command performed in the current scenario
WHEN  its timer expires
THEN  that command gets one Again rating at once, and ending the run before the next scenario loads adds none

GIVEN the last life
WHEN  the timer expires
THEN  the scenario is rated exactly once
```
