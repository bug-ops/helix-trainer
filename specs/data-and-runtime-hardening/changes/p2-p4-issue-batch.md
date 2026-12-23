---
aliases:
  - Windows Paste Is an Accepted Limitation (delta)
tags:
  - sdd
  - delta
  - runtime-hardening
created: 2026-12-23
status: proposed
related:
  - "[[data-and-runtime-hardening/spec]]"
  - "[[constitution]]"
---

# Delta: Windows Paste Is an Accepted Limitation

> [!info] Change
> Open delta against [[data-and-runtime-hardening/spec]] for the P2-P4 issue batch (#798). Merged into the spec and archived at spec sync.

## ADDED

None.

## MODIFIED

### FR-177 (#696, #798)

**Old**: "this requirement is not met there (#798)."

**New**: this is an accepted limitation of `crossterm` (user decision: no paste detector); this requirement is not met on Windows, which is tracked by #808.

## REMOVED

None.

## Deviations

_Filled at spec sync._
