---
aliases:
  - Every Recorded Key Is Visible (delta)
tags:
  - sdd
  - delta
  - ui
created: 2026-12-17
status: draft
related:
  - "[[key-history-popup-training-overlap/spec]]"
  - "[[constitution]]"
---

# Delta: Every Recorded Key Is Visible

> [!info] Change
> **Issues**: #719. Open delta of [[key-history-popup-training-overlap/spec]]; applied to it and archived at spec sync.

## ADDED

### FR-006

EVERY recorded key SHALL be visible in the key-history popup. Big text is used only WHEN every character of the shown history has a glyph in the big-text font (printable ASCII) and it fits; otherwise the history is drawn as plain text. Recorded labels are unchanged, and FR-001 to FR-004 still bound the popup.

**Priority**: must

### Acceptance criteria

```
GIVEN arrow keys enabled in Normal mode
WHEN Left is pressed, or Enter or Backspace in Insert mode
THEN the popup shows the key as plain text
```

## MODIFIED

None.

## REMOVED

None.


## Deviations

None yet.
