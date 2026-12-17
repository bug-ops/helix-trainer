---
aliases:
  - Counts Reach Commands and Recorders Store Typed Actions (delta)
tags:
  - sdd
  - delta
  - input
  - helix-core
created: 2026-12-17
status: draft
related:
  - "[[module-layering-and-typed-commands/spec]]"
  - "[[constitution]]"
---

# Delta: Counts Reach Commands and Recorders Store Typed Actions

> [!info] Change
> **Issues**: #716, #701. Open delta of [[module-layering-and-typed-commands/spec]]; applied to it and archived at spec sync.

## ADDED

### FR-014

THE macro recorder, the dot-repeat recorder and the count path SHALL keep typed values (`RecordedAction`, `InsertEntryCommand`, a typed count) and SHALL NOT render a command to a string and parse it again.

**Priority**: must

## MODIFIED

### Out of Scope, the count exception (section 1)

**Old:** ONE user-approved, documented exception: after #555 a count typed before a command that does not accept one (`.`, `r`, surround, text objects, prompts, command-line mode, `Escape`) is `CountNotAccepted`, and a count before `Q` or before register operations is ignored. ... This is a KNOWN DIVERGENCE from hx ...

**New:** A count never rejects a command; its behavior follows FR-025 and FR-070 of [[helix-core-post-25-07-1-upgrade-readiness/changes/p1-p3-issue-batch]]. The only remaining known divergence is that counted text objects and counted surround run once.

## REMOVED

None.


## Deviations

None yet.
