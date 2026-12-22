---
aliases:
  - Counted and Register Commands Advance Practice Quests (delta)
tags:
  - sdd
  - delta
  - gamification
  - quests
created: 2026-12-22
status: implemented
related:
  - "[[arcade-gamification-session-fixes/spec]]"
  - "[[constitution]]"
---

# Delta: Counted and Register Commands Advance Practice Quests

> [!info] Change
> Merged into [[arcade-gamification-session-fixes/spec]] (section 14) on 2026-12-22.
> **Issues**: #771. User decision, 2026-12-22.

## ADDED

None.

## MODIFIED

### FR-043

**Old**: WHEN an executed Normal-mode command is compared with a `CommandPractice` quest THE SYSTEM SHALL compare the bare skill: `ms`, `md`, `mr` and `r` advance their quest whatever their character arguments and count (`md(`, `mr([`, `rx`). This applies to quest matching only; FSRS card ids, `commands_used_today` and `Exploration` quests keep their current command form.

**New**: WHEN an executed Normal-mode command is compared with a `CommandPractice` quest THE SYSTEM SHALL compare the base command: every counted form advances it (`3w` counts for `w`, `2o` for `o`), every register form advances it (`"ay` counts for `y`, `"a2p` for `p`), and `ms`, `md`, `mr` and `r` advance their quest whatever their character arguments (`md(`, `mr([`, `rx`). One execution advances the quest by one, whatever the count. Exception: a counted `gg` (`2gg`) is the goto-line command `2G`, indistinguishable from a typed `2G`, and SHALL NOT advance the `gg` quest. This applies to practice-quest matching only; FSRS card ids, `commands_used_today` and `Exploration` quests keep their current command form.

**Priority**: must

## REMOVED

None.

## Deviations

None.
