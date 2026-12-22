---
aliases:
  - Command Practice Quests Match the Practised Skill (delta)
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

# Delta: Command Practice Quests Match the Practised Skill

> [!info] Change
> Merged into [[arcade-gamification-session-fixes/spec]] on 2026-12-22.
> **Issues**: #756.

## ADDED

### FR-043

WHEN an executed Normal-mode command is compared with a `CommandPractice` quest THE SYSTEM SHALL compare the bare skill: `ms`, `md`, `mr` and `r` advance their quest whatever their character arguments and count (`md(`, `mr([`, `rx`). This applies to quest matching only; FSRS card ids, `commands_used_today` and `Exploration` quests keep their current command form.

**Priority**: must

### FR-044

Every `command` of a `command_practice` quest in `quests/en/daily.toml` SHALL be producible by some executed command, checked by a test. The quests naming `yy`, `0` and `$`, which are not Helix commands, SHALL name `y`, `gh` and `gl`, and the quest naming `G` (bare `G` is a no-op, as in `hx`) SHALL name `ge`, with matching user-visible texts. A stored quest with an old name is not migrated; it is replaced at the next daily reset.

**Priority**: must

## MODIFIED

None.

## REMOVED

None.

## Deviations

- FR-044: the `G` quest was renamed to `ge` as well (found in live testing, approved by the team lead).
