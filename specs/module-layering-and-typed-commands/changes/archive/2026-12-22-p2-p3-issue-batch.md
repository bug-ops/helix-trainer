---
aliases:
  - Counts Reach Text Objects and Surround (delta)
tags:
  - sdd
  - delta
  - helix
created: 2026-12-21
status: implemented
related:
  - "[[module-layering-and-typed-commands/spec]]"
  - "[[constitution]]"
---

# Delta: Counts Reach Text Objects and Surround

> [!info] Change
> **Issues**: #737. Merged into [[module-layering-and-typed-commands/spec]] on 2026-12-22.

## MODIFIED

### Out of Scope, second bullet

**Old**: "The only remaining known divergence is that counted text objects and counted surround run once".

**New**: The sentence is removed: the count is carried in the typed `NormalCommand::TextObject` and `NormalCommand::Surround` (FR-070 of [[helix-core-post-25-07-1-upgrade-readiness/spec]]), as a non-zero typed value and not as a re-parsed string.
