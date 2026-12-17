---
aliases:
  - A Point Target Means the Block Cursor on One Grapheme (delta)
tags:
  - sdd
  - delta
  - scenarios
  - helix-core
created: 2026-12-17
status: draft
related:
  - "[[scenario-cursor-spec/spec]]"
  - "[[constitution]]"
---

# Delta: A Point Target Means the Block Cursor on One Grapheme

> [!info] Change
> **Issues**: #712. Open delta of [[scenario-cursor-spec/spec]]; applied to it and archived at spec sync.

## ADDED

### FR-006

A `Point` target SHALL be satisfied only WHEN both hold: the block cursor of the primary range (helix-core `Range::cursor`) is on the target, AND the primary range covers at most one grapheme. A `Points` target applies the same two conditions to every range, compared order-independently (user decision 2026-12-17). Selection direction and width beyond this are not compared. `Range` and `Ranges` targets are unchanged.

**Priority**: must

### FR-007

THE training progress indicator SHALL measure cursor distance from the same block cursor.

**Priority**: must

### FR-008

THE scenarios whose canonical solution ends with a wider selection SHALL use `selection` targets with the hx 25.07.1 end range (character offsets `from..to`):

| Scenario | Range |
|---|---|
| `combined_move_005` | 0..3 |
| `append_mode_001` | 20..22 |
| `repeat_insert_001` | 4..7 |
| `writing_link_construction_001` | 4..24 |
| `find_prev_char_001` | 16..21 |
| `till_prev_char_001` | 20..26 |

An alternative solution that ends with another selection does not complete these scenarios (accepted).

**Priority**: must

### Acceptance criteria

```
GIVEN training scenario "Navigate multiline code"
WHEN the player presses x x
THEN the scenario is not completed

GIVEN find_prev_char_001
WHEN the player presses h four times (block cursor on the old target, point selection)
THEN the scenario is not completed

GIVEN all bundled scenarios
WHEN each canonical solution runs
THEN every scenario completes
```

## MODIFIED

None.

## REMOVED

None.

> [!note]
> Selection width is not required to equal one exactly: a point (zero-width) range also satisfies a `Point` target.

## Deviations

None yet.
