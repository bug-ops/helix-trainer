---
aliases:
  - Specialist Rewards a Whole Command Category (delta)
tags:
  - sdd
  - delta
  - gamification
created: 2026-12-21
status: implemented
related:
  - "[[arcade-gamification-session-fixes/spec]]"
  - "[[constitution]]"
---

# Delta: Specialist Rewards a Whole Command Category

> [!info] Change
> **Issues**: #735 (user decision 2026-12-21). Merged into [[arcade-gamification-session-fixes/spec]] on 2026-12-22.

## ADDED

### FR-042

The `Specialist` achievement SHALL unlock WHEN at least one command category is mastered, where:

- **tracked command**: a command that has a card in `PerformanceTracker` (`all_commands()`);
- **category**: the `helix::registry::metadata::Category` of the command registry entry whose key equals the card's `CommandId`. It is not `ScenarioCategory`. A card with no registry entry belongs to no category and neither counts nor blocks;
- **mastered category**: it holds at least TWO tracked commands and every one of them is at `MasteryLevel::Master`.

The two-command minimum keeps the condition distinct from `MasterOneCommand`. An already unlocked `Specialist` stays unlocked; `MasterOneCommand` and `MasterTenCommands` are unchanged. The achievement description in the locales states the new condition.

**Priority**: must

## Acceptance criteria

```
GIVEN one tracked command at Master
THEN  MasterOneCommand unlocks and Specialist does not

GIVEN two tracked commands of one category, both Master
THEN  Specialist unlocks

GIVEN a category with a Master command and a tracked command below Master, and no other mastered category
THEN  Specialist stays locked
```
