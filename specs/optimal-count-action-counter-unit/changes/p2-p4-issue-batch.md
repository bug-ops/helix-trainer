---
aliases:
  - Completion Rule Requiring All Taught Commands and a View Target (delta)
tags:
  - sdd
  - delta
  - scenarios
  - scoring
created: 2026-12-23
status: proposed
related:
  - "[[optimal-count-action-counter-unit/spec]]"
  - "[[constitution]]"
---

# Delta: Completion Rule Requiring All Taught Commands and a View Target

> [!info] Change
> Open delta against [[optimal-count-action-counter-unit/spec]] for the P2-P4 issue batch (#785, #800). Merged into the spec and archived at spec sync.

## ADDED

None.

## MODIFIED

### FR-006 (#800)

**New**: `CompletionRule` has a third variant `AfterAllTaughtCommands`, set as `completion = "after_all_taught_commands"`.

### FR-007 (#800)

**New**: WHERE a scenario uses `AfterAllTaughtCommands` THE SYSTEM SHALL complete it only when the `AfterTaughtCommands` conditions hold AND every `commands_taught` id was used in this run; a reset forgets the used ids.

### FR-008 (#800, #785)

**New**: the one predicate also receives the used command ids, read only by `AfterAllTaughtCommands`. The target comparison is one function used by every path: text and selection snapshot, plus `view.target` when the scenario sets it ([[helix-core-post-25-07-1-upgrade-readiness/changes/p2-p4-issue-batch]] FR-090).

### FR-010 and FR-011 (#800)

**New**: the empty `commands_taught` load error and the documented-solution check apply to `AfterAllTaughtCommands` too.

## REMOVED

None.

## Deviations

_Filled at spec sync._
