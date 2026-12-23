---
aliases:
  - View Command Scenarios and Required Commands (delta)
tags:
  - sdd
  - delta
  - scenarios
created: 2026-12-23
status: implemented
related:
  - "[[scenario-coverage-for-implemented-commands/spec]]"
  - "[[constitution]]"
---

# Delta: View Command Scenarios and Required Commands

> [!info] Change
> Merged into [[scenario-coverage-for-implemented-commands/spec]] on 2026-12-23 (P2-P4 issue batch (#785, #791, #800)).

## ADDED

### FR-042 (#785)

THE SYSTEM SHALL provide one scenario each for `zz`, `zt`, `zb` and `zm` with a view target ([[helix-core-post-25-07-1-upgrade-readiness/changes/archive/2026-12-23-p2-p4-issue-batch]] FR-090), all pinned, all `after_taught_commands`. With 24 rows and the cursor on line 30 the view starts are `zt` 25, `zz` 19, `zb` 12. The `zb` scenario starts with a move (cursor line 40, `10k`, `zb`), because the first view is already the bottom one. The `zm` scenario needs a long line and pinned `cols`. The Target panel draws the target view.

**Priority**: must

## MODIFIED

### FR-026 and Q-001 (#646, #785)

**Old**: Q-001 decided option a: `zz`, `zt`, `zb`, `zm` stay on the allow-list as not assertable.

**New** (user decision): Q-001 is decided option c, an optional scenario field. The four keys are taught (FR-042) and leave the allow-list.

### FR-029 (#785, #791)

**Old**: content `Alt-x` (#141) and `zz`, `zt`, `zb`, `zm`.

**New**: content `Alt-x`, citing #807; no view key.

### SC-002

**Old**: "`Alt-x`, `zz`, `zt`, `zb`, `zm` and the Q-005 keys only".

**New**: `Alt-x` and the Q-005 keys only.

### FR-040 (#676, #800)

**Old**: `search_selection_001` SHALL use `completion = "after_taught_commands"`.

**New**: it SHALL use `completion = "after_all_taught_commands"` ([[optimal-count-action-counter-unit/changes/archive/2026-12-23-p2-p4-issue-batch]]), so `/count` followed by `n` presses alone does not complete it.

### Section 7, Out of Scope / Ask First

**Old**: adding an optional scenario TOML field (Q-001 option c) is excluded.

**New**: the `[scenarios.metadata.view]` field is approved.

## REMOVED

- Deviations "#676: the scenario can still be won without `Alt-*`", "#646: the missing `zz`, `zt`, `zb` scenarios are #785" and "#676: the `/count n n n` residual is #800".

## Deviations

None. The `Alt-x` scenario is #807.
