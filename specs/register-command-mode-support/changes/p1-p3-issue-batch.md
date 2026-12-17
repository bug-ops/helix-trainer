---
aliases:
  - Dot Repeat Writes to the Default Register (delta)
tags:
  - sdd
  - delta
  - helix-core
created: 2026-12-17
status: draft
related:
  - "[[register-command-mode-support/spec]]"
  - "[[constitution]]"
---

# Delta: Dot Repeat Writes to the Default Register

> [!info] Change
> **Issues**: #673. Open delta of [[register-command-mode-support/spec]]; applied to it and archived at spec sync.

## ADDED

None.

## MODIFIED

### Edge case "`.` (repeat) of a register-scoped command" (section 13)

**Old:** Repeats with the same typed register.

**New:** Replays into the default register `"`, as hx 25.07.1 (which replays with no register selected); the originally named register is not written again.

## REMOVED

None.


## Deviations

None yet.
