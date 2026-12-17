---
aliases:
  - Scenario History and Quest Progress Keep Their Invariants (delta)
tags:
  - sdd
  - delta
  - learning
  - gamification
created: 2026-12-17
status: draft
related:
  - "[[profile-invariants-and-private-fields/spec]]"
  - "[[constitution]]"
---

# Delta: Scenario History and Quest Progress Keep Their Invariants

> [!info] Change
> **Issues**: #704. Open delta of [[profile-invariants-and-private-fields/spec]]; applied to it and archived at spec sync.

## ADDED

### FR-007

THE fields of `ScenarioCompletion` SHALL be private and read through accessors. The mastery level is derived from the counters; it is still serialized (the wire format does not change) and ignored on read.

**Priority**: must

### FR-008

LOADING a scenario history entry that violates an invariant SHALL repair it, continue and log one `warn` per repair: `perfect_count` and `attempts_today` are clamped to `attempts`; a `first_attempt` later than `last_attempt` is lowered to `last_attempt`.

**Priority**: must

### FR-009

Counted quest goals SHALL hold `Progress { target: NonZeroU32, current }` with `current <= target` by construction; advancing saturates at the target and the goal is complete exactly when `current == target`. `Quest.quest_type` is private.

**Priority**: must

### FR-010

LOADING a quest with `target = 0` SHALL repair it to 1, and `current > target` to `target`, and an Exploration `commands_used` larger than `target` to `target` entries (one warning), with a `warn` log, without changing the serialized layout. FR-005 applies: each repair of FR-008 and FR-010 has a legacy fixture.

**Priority**: must

## MODIFIED

None.

## REMOVED

None.


## Deviations

- #704 (architect-approved): an oversized Exploration `commands_used` is cut to the target size on load with one warning; FR-010 covers it.
