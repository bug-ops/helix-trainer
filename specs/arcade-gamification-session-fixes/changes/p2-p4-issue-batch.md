---
aliases:
  - Typed Performance Point, Shared Editor Layout, Quest Plurals (delta)
tags:
  - sdd
  - delta
  - gamification
  - arcade
created: 2026-12-23
status: proposed
related:
  - "[[arcade-gamification-session-fixes/spec]]"
  - "[[constitution]]"
---

# Delta: Typed Performance Point, Shared Editor Layout, Quest Plurals

> [!info] Change
> Open delta against [[arcade-gamification-session-fixes/spec]] for the P2-P4 issue batch (#803, #804, #629). Merged into the spec and archived at spec sync.

## ADDED

### FR-058 (#804)

THE scenario-completion quest description SHALL use a singular form for a target of one and a plural form otherwise.

**Priority**: should

## MODIFIED

### FR-023 (#529, #629)

**New**: the rule also covers the editor panel: the inner panel size that the view follows and the size that is rendered come from the same pure layout functions.

### FR-057 (#675, #803)

**Old**: only the constructors take distinct types.

**New**: the `PerformancePoint` fields `time_ratio` and `efficiency` are typed `Ratio` and `Efficiency`, and `new` stores them as given. Breaking change.

## REMOVED

- Deviation "`PerformancePoint` still exposes `time_ratio` and `efficiency` as public `f64` fields (#803)".

## Deviations

_Filled at spec sync._
