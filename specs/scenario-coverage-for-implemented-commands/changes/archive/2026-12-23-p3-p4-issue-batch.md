---
aliases:
  - View Commands, Search-Selection Scenario and New Motions (delta)
tags:
  - sdd
  - delta
  - scenarios
created: 2026-12-22
status: implemented
related:
  - "[[scenario-coverage-for-implemented-commands/spec]]"
  - "[[constitution]]"
---

# Delta: View Commands, Search-Selection Scenario and New Motions (delta)

> [!info] Change
> Merged into [[scenario-coverage-for-implemented-commands/spec]] on 2026-12-23 (P3-P4 issue batch). The behavior reference is `hx` 25.07.1 with an empty configuration; tests assert text and selection.

## ADDED

### FR-040 (#676)

`search_selection_001` SHALL use `completion = "after_taught_commands"`, so reaching the target with a plain `/count` search alone does not complete it.

**Priority**: must

### FR-041 (#720)

THE SYSTEM SHALL provide at least one scenario each for `(`, `)` and `g.`, following FR-001 to FR-010, with expected results recorded from `hx` 25.07.1.

**Priority**: must

## MODIFIED

### FR-025 (#646)

**Old**: priority `should`.

**New**: `must`; the text is unchanged (`zj`, `zk`, document of at least 60 lines, cursor taken from `hx` goldens).

### FR-026 (#646, Q-001 decided: option a)

**Old**: "UNTIL Q-001 is decided they are on the guard allow-list".

**New**: `zz`, `zt`, `zb` and `zm` stay on the allow-list with the reason "view-only, not assertable by target". `zm` stays permanently (no horizontal view). Scenarios for `zz`, `zt` and `zb` are missing and belong to a pending follow-up issue: the editor panel centres on the cursor and ignores the simulator view, so these keys have no visible effect yet. Allow-list reasons SHALL cite that follow-up issue, not #646.

### FR-029

**Old** (initial content): `Alt-x` (#141) and the group E keys while Q-001 is open.

**New**: after this batch the allow-list holds no `zj` or `zk`; it keeps `Alt-x` and `zz`, `zt`, `zb`, `zm` per FR-026, plus entries justified elsewhere in this spec.

## REMOVED

Section 7: open question Q-001 (decided as above; option b, chaining a paging key, stays rejected).

## Deviations

- #676: the scenario can still be won without `Alt-*` by `/count n n n` or `/count N n`, because `n` is itself a taught command. A follow-up needs a completion rule that requires `Alt-*`.
- #646: both view scenarios use `completion = "after_taught_commands"`, because `40G` and `7G` solved them.
- #720: the rotation scenarios pick the third and fourth of five selections and the `g.` scenario uses `after_taught_commands`, so that no shorter solution exists (FR-008); a test searches for shortcuts.
- #646: the missing `zz`, `zt`, `zb` scenarios are #785; the editor panel that ignores the view offset is #784.
- #676: the `/count n n n` residual is #800.
