# Scenarios and quests authoring guide

This guide explains how to create training scenarios and daily quests for Helix Trainer. Scenarios teach specific Helix commands through interactive exercises, while quests provide daily goals to motivate practice.

## Table of contents

- [Scenario format](#scenario-format)
  - [Required fields](#required-fields)
  - [Optional fields](#optional-fields)
  - [Metadata fields](#metadata-fields)
- [Scenario examples](#scenario-examples)
  - [Movement scenario](#movement-scenario)
  - [Editing scenario](#editing-scenario)
  - [Selection scenario](#selection-scenario)
  - [Text object scenario](#text-object-scenario)
  - [Surround scenario](#surround-scenario)
  - [Search scenario](#search-scenario)
- [Quest format](#quest-format)
  - [Quest types](#quest-types)
  - [Quest conditions](#quest-conditions)
- [Quest examples](#quest-examples)
  - [Command practice quest](#command-practice-quest)
  - [Scenario completion quest](#scenario-completion-quest)
  - [Speed run quest](#speed-run-quest)
  - [Time invested quest](#time-invested-quest)
  - [Exploration quest](#exploration-quest)
- [Validation rules and limits](#validation-rules-and-limits)
- [Best practices](#best-practices)
- [Testing scenarios](#testing-scenarios)

---

## Scenario format

Scenarios are defined in TOML files under `scenarios/<locale>/`. Each file contains an array of `[[scenarios]]` entries. The files are compiled into the binary: list a new file in `src/config/scenarios/embedded.rs` (a test fails when an English file is missing there) and rebuild.

The format is strict: an unknown key in a scenario or in its metadata is a load error that names the key.

### Required fields

| Field | Type | Description |
|-------|------|-------------|
| `id` | string | Unique identifier (alphanumeric + underscore, max 64 chars) |
| `name` | string | Short display name |
| `description` | string | What the user needs to accomplish |
| `setup` | table | Initial editor state |
| `target` | table | Expected final state |
| `solution` | table | Optimal command sequence |
| `scoring` | table | Scoring configuration |

`[scenarios.solution]` needs both `commands` and `description`.

#### Setup table

```toml
[scenarios.setup]
file_content = "hello world"      # Initial buffer content
cursor_position = [0, 0]          # [row, col] - 0-indexed; exactly ONE of cursor_position,
                                   # selection = [r0, c0, r1, c1], cursors = [[row, col], ...]
                                   # or selections = [[r0, c0, r1, c1], ...] is allowed
language = "rs"                   # Optional: "rs", "md" or "py" (syntax highlighting and indentation
                                   # rules); defaults to "rs" when omitted; any other value,
                                   # including an empty string, is a scenario load error
```

#### Target table

```toml
[scenarios.target]
file_content = "hello world"      # Expected final content
cursor_position = [0, 5]          # Expected block cursor; same exactly-one rule as the setup table
```

Use `cursors` and `selections` for multi-cursor scenarios (up to 100 entries each).

`cursor_position` in a target names the block cursor, the highlighted character that Helix draws. The scenario completes only when the content matches, the block cursor is on that character, and the selection covers at most one grapheme. `cursors` follows the same rule for every cursor; a single target position checks the primary selection only.

Many Helix motions select what they cross: `w`, `f`, `F` and `T` leave a wider selection, so a `cursor_position` target never matches after them. When your solution ends with a wide selection, write a `selection` target instead:

```toml
[scenarios.target]
file_content = "hello world"
selection = [0, 0, 0, 6]          # [r0, c0, r1, c1], end column exclusive: "hello "
```

Selection targets compare the ends of every selection and ignore its direction.

#### Solution table

```toml
[scenarios.solution]
commands = ["w"]                  # Optimal command sequence
description = "Press 'w' to move to next word"
```

#### Scoring table

```toml
[scenarios.scoring]
optimal_count = 1                 # Must equal the number of entries in solution.commands
max_points = 100                  # Maximum score achievable
tolerance = 0                     # Extra commands allowed before penalty
```

### Optional fields

| Field | Type | Description |
|-------|------|-------------|
| `hints` | array | Help text shown to user (max 10) |
| `metadata` | table | Category, difficulty, tags |

### Metadata fields

```toml
[scenarios.metadata]
category = "movement"              # movement, editing, clipboard, search, selection, textobjects,
                                   # advanced, registers, writing, multi, other
difficulty = "beginner"            # beginner, intermediate, advanced
tags = ["word", "motion"]          # Flexible filtering tags
commands_taught = ["w"]            # Commands this scenario teaches
prerequisites = ["move_right_001"] # Scenarios to complete first
```

The keys removed in 0.7.0 (`alternatives`, `estimated_time_seconds`, `locale`) make the file fail to load. Category and difficulty values are lowercase.

### Completion rule

By default a scenario completes as soon as the editor matches the target. When a shortcut could reach the target without the command you are teaching, set `completion` in the metadata:

```toml
[scenarios.metadata]
commands_taught = ["zj"]
completion = "after_taught_commands"
```

| Value | Completes when the target matches and... |
|-------|------------------------------------------|
| `target_state` (default) | nothing else is required |
| `after_taught_commands` | the last action is one of `commands_taught` and it caused the match |
| `after_all_taught_commands` | as above, and every command in `commands_taught` was used |

The last two need a non-empty `commands_taught`. A count does not matter: `2u` counts as `u`.

### View

The editor view follows the panel on screen. A scenario whose solution depends on the view size pins it, so it plays the same on every terminal:

```toml
[scenarios.metadata.view]
rows = 24                          # pinned number of lines
cols = 40                          # pinned number of display columns
target = "center"                  # optional: top, center, bottom or middle
```

`target` adds the view alignment to the goal (`zt`, `zz`, `zb`, `zm`). `top`, `center` and `bottom` need `rows`; `middle` needs `cols`.

---

## Scenario examples

### Movement scenario

Basic cursor movement using `w` (word forward):

```toml
[[scenarios]]
id = "word_forward_001"
name = "Move to next word"
description = "Use 'w' to jump to the start of the next word"

hints = [
    "'w' moves forward to the start of the next word",
    "This is faster than pressing 'l' multiple times",
]

[scenarios.setup]
file_content = "hello world"
cursor_position = [0, 0]

[scenarios.target]
file_content = "hello world"
selection = [0, 0, 0, 6]

[scenarios.solution]
commands = ["w"]
description = "Press 'w' to move to 'world'"

[scenarios.scoring]
optimal_count = 1
max_points = 100
tolerance = 0

[scenarios.metadata]
category = "movement"
difficulty = "beginner"
tags = ["word", "motion", "forward"]
commands_taught = ["w"]
```

### Editing scenario

Join lines using `J`:

```toml
[[scenarios]]
id = "join_lines_001"
name = "Join two lines"
description = "Use 'J' to join the current line with the next line"

hints = [
    "'J' joins lines by removing the newline",
    "A space is added between the joined content",
]

[scenarios.setup]
file_content = "hello\nworld"
cursor_position = [0, 0]

[scenarios.target]
file_content = "hello world"
cursor_position = [0, 0]

[scenarios.solution]
commands = ["J"]
description = "Press 'J' to join lines (adds space)"

[scenarios.scoring]
optimal_count = 1
max_points = 100
tolerance = 0

[scenarios.metadata]
category = "editing"
difficulty = "intermediate"
tags = ["join", "lines", "editing"]
commands_taught = ["J"]
```

### Selection scenario

Select current line using `x`:

```toml
[[scenarios]]
id = "select_line_001"
name = "Select current line"
description = "Use 'x' to select the entire current line"

hints = [
    "'x' selects the current line including the newline",
    "Use 'xd' to delete a line (select + delete)",
]

[scenarios.setup]
file_content = "line 1\nline 2\nline 3"
cursor_position = [1, 0]

[scenarios.target]
file_content = "line 1\nline 2\nline 3"
selection = [1, 0, 2, 0]

[scenarios.solution]
commands = ["x"]
description = "Press 'x' to select line 2"

[scenarios.scoring]
optimal_count = 1
max_points = 100
tolerance = 0

[scenarios.metadata]
category = "selection"
difficulty = "beginner"
tags = ["select", "line"]
commands_taught = ["x"]
```

### Text object scenario

Select inside word using `miw`:

```toml
[[scenarios]]
id = "text_object_miw_001"
name = "Select inside word"
description = "Use 'miw' to select the word under cursor"

hints = [
    "'mi' starts match-inside, followed by the object type",
    "'w' is the word object",
    "'miw' selects just the word characters, not surrounding spaces",
]

[scenarios.setup]
file_content = "hello beautiful world"
cursor_position = [0, 6]

[scenarios.target]
file_content = "hello beautiful world"
selection = [0, 6, 0, 15]

[scenarios.solution]
commands = ["miw"]
description = "Press 'miw' to select 'beautiful'"

[scenarios.scoring]
optimal_count = 1
max_points = 100
tolerance = 0

[scenarios.metadata]
category = "selection"
difficulty = "intermediate"
tags = ["text-object", "word", "selection"]
commands_taught = ["miw"]
```

### Surround scenario

Delete surrounding parentheses using `md(`:

```toml
[[scenarios]]
id = "surround_delete_parens_001"
name = "Delete surrounding parentheses"
description = "Use 'md(' to remove the parentheses around text"

hints = [
    "'md' enters surround delete mode, then type the character to delete",
    "Cursor must be inside the pair to delete",
]

[scenarios.setup]
file_content = "(hello) world"
cursor_position = [0, 3]

[scenarios.target]
file_content = "hello world"
cursor_position = [0, 2]

[scenarios.solution]
commands = ["md("]
description = "Press 'md(' to delete the parentheses"

[scenarios.scoring]
optimal_count = 1
max_points = 100
tolerance = 0

[scenarios.metadata]
category = "editing"
difficulty = "intermediate"
tags = ["surround", "delete", "parentheses"]
commands_taught = ["md"]
```

### Search scenario

Select a word with `miw`, use it as the search pattern with `*`, and jump with `n`. `*` searches for the current selection (it does not select the word under the cursor), so the word must be selected first:

```toml
[[scenarios]]
id = "search_word_001"
name = "Search word forward"
description = "Select a word, use '*' to search for it and 'n' to jump to the next match"

hints = [
    "'miw' selects the word under the cursor",
    "'*' uses the current selection as the search pattern; it does not move",
    "'n' jumps to next match",
]

[scenarios.setup]
file_content = "hello world hello there"
cursor_position = [0, 0]

[scenarios.target]
file_content = "hello world hello there"
selection = [0, 12, 0, 17]

[scenarios.solution]
commands = ["miw", "*", "n"]
description = "Select 'hello' with 'miw', press '*' to set it as the search pattern, then 'n' to jump to the next match"

[scenarios.scoring]
optimal_count = 3
max_points = 100
tolerance = 0

[scenarios.metadata]
category = "search"
difficulty = "beginner"
tags = ["search", "word", "forward"]
commands_taught = ["*", "n"]
```

---

## Quest format

The daily streak grows when a quest completes, at most once per local day. A day without a completed quest does not count, even if you practiced or launched the app: missing such a day breaks the streak. A streak freeze, if you hold one, covers a lapse of up to two days instead.

Quests are defined in `quests/<locale>/daily.toml`. Each file requires a `[metadata]` section and an array of `[[quests]]` entries.

```toml
[metadata]
version = "1.0"
locale = "en"

[[quests]]
id = "quest_id"
type = "command_practice"
difficulty = "easy"

[quests.params]
# Type-specific parameters
```

A quest template has no `name` or `description`: the loader rejects both keys. The player-visible text comes from `locales/<locale>.toml`, keyed by the quest `id`:

```toml
[quests.quest_id]
name = "Quest Name"
description = "Move forward %{target} words using '%{command}'"
```

`description` may use `%{target}` (`command_practice`, `scenario_completion`, `exploration`), `%{command}` (`command_practice`) and `%{minutes}` (`time_invested`), filled from the quest parameters. A `speed_run` description is plain text. Every template `id` needs both keys; a test fails when one is missing or a placeholder is left unresolved.

Achievement text follows the same scheme: `[achievements.<AchievementId>]` with `name` and `description` in the locale file.

### Quest types

| Type | Description | Parameters |
|------|-------------|------------|
| `command_practice` | Use a command N times | `command`, `target` |
| `scenario_completion` | Complete N scenarios | `target` |
| `speed_run` | Complete scenario within time limit | `scenario_id`, `time_limit_seconds` |
| `time_invested` | Practice for N minutes | `target_minutes` |
| `exploration` | Use N different commands | `target_commands` |

### Quest conditions

Optional unlock conditions:

```toml
[quests.conditions]
min_level = 5                     # Minimum player level
max_level = 10                    # Maximum player level (for easy quests)
requires_commands = ["w", "b"]    # Commands player must have used
requires_scenarios = ["word_001"] # Scenarios player must have completed
```

Optional XP override:

```toml
[quests.xp]
base_reward = 50                  # Custom XP reward (max 1000)
```

---

## Quest examples

### Command practice quest

```toml
[[quests]]
id = "cmd_w_easy"
type = "command_practice"
difficulty = "easy"

[quests.params]
command = "w"
target = 5
```

### Scenario completion quest

```toml
[[quests]]
id = "scenario_3_medium"
type = "scenario_completion"
difficulty = "medium"

[quests.params]
target = 3
```

### Speed run quest

```toml
[[quests]]
id = "speed_delete_hard"
type = "speed_run"
difficulty = "hard"

[quests.params]
scenario_id = "delete_line_001"
time_limit_seconds = 5

[quests.conditions]
requires_scenarios = ["delete_line_001"]
```

### Time invested quest

```toml
[[quests]]
id = "time_10_medium"
type = "time_invested"
difficulty = "medium"

[quests.params]
target_minutes = 10
```

### Exploration quest

```toml
[[quests]]
id = "explore_10_hard"
type = "exploration"
difficulty = "hard"

[quests.params]
target_commands = 10
```

---

## Validation rules and limits

### Scenario limits

| Limit | Value | Description |
|-------|-------|-------------|
| `MAX_SCENARIOS_PER_FILE` | 100 | Maximum scenarios in one TOML file |
| `MAX_SCENARIO_FILE_SIZE` | 10 MB | Maximum file size |
| `MAX_FILE_CONTENT_LENGTH` | 100,000 | Maximum characters in `file_content` |
| `MAX_COMMAND_SEQUENCE_LENGTH` | 100 | Maximum commands in solution |
| `MAX_HINTS` | 10 | Maximum hints per scenario |
| `MAX_CURSORS_PER_SCENARIO` | 100 | Maximum entries in `cursors` |
| `MAX_SELECTIONS_PER_SCENARIO` | 100 | Maximum entries in `selections` |
| ID max length | 64 | Characters in `id` field |
| ID format | alphanumeric + `_` | Valid characters for `id` |

### Quest limits

| Limit | Value | Description |
|-------|-------|-------------|
| `MAX_QUEST_TEMPLATES_PER_FILE` | 100 | Maximum quests in one file |
| `MAX_QUEST_TARGET` | 100 | Maximum `target` and `target_minutes` |
| `MAX_QUEST_COMMAND_NAME_LENGTH` | 10 | Maximum length of `command` |
| `MAX_SPEED_RUN_TIME_SECONDS` | 3600 | Maximum speed run time (1 hour) |
| `MAX_CUSTOM_XP_REWARD` | 1000 | Maximum custom XP reward |
| `MAX_REQUIRED_CONDITIONS` | 20 | Maximum conditions per quest |

### Position limits

| Limit | Value | Description |
|-------|-------|-------------|
| Maximum row/column | 10,000 | For cursor and selection positions |

---

## Best practices

### Scenario design

1. **Start simple** - Begin with single-command scenarios, then combine commands
2. **Use realistic content** - Use code snippets or prose that reflects real editing
3. **Validate cursor positions** - Ensure positions are within content bounds
4. **Test your solutions** - Verify the command sequence achieves the target
5. **Write clear hints** - Explain the command without giving away the answer

### Naming conventions

- **IDs**: Use pattern `<category>_<command>_<number>` (e.g., `word_forward_001`)
- **Names**: Short, action-oriented (e.g., "Move to next word")
- **Descriptions**: Full sentence explaining the goal

### Content guidelines

- Keep `file_content` small (under 500 characters for basic scenarios)
- Use `\n` for newlines in content strings
- A multi-key command such as `miw` is one entry in `commands`, so it counts once in `optimal_count`
- Set appropriate difficulty based on command complexity

### Quest balance

| Difficulty | Target range | Typical commands |
|------------|--------------|------------------|
| Easy | 1-10 | Basic movement (h, j, k, l, w, b) |
| Medium | 3-15 | Editing, clipboard (d, y, p, c) |
| Hard | 5-30 | Advanced (text objects, surround) |

---

## Testing scenarios

### Run validation tests

```bash
# Validate all scenarios load and execute correctly
cargo nextest run test_all_scenarios_execute

# Run all scenario tests
cargo nextest run scenario
```

### Compare with Helix

The differential runner types each scenario solution into a real `hx` and compares the result with the trainer. It needs `hx` 25.07.1 and `tmux` on `PATH`, and checks the scenarios whose setup is a single cursor:

```bash
cargo run --no-default-features --example hx_differential -- --scenarios
```

A difference not listed in `src/helix/simulator/tests/hx_known_divergences.toml` fails the run, and so does a listed scenario that no longer differs. Without `--scenarios`, the runner replays the recorded cases in `hx_goldens.toml`. CI runs both modes in the `Helix Differential` workflow, which is not a required check.

### Validate quest loading

```bash
# Validate all quests load correctly
cargo nextest run quest

# Specific quest validation
cargo nextest run test_validate_all_quest_templates
```

### Manual testing

1. Add your scenario to the appropriate TOML file
2. Run the trainer: `cargo run --release`
3. Navigate to your scenario and test it
4. Verify:
   - Initial state matches `setup`
   - Solution commands achieve `target`
   - Scoring works correctly
   - Hints are helpful

> [!TIP]
> Use `cargo nextest run test_all_scenarios_execute --no-capture` to see detailed output for failed scenarios.

### Common issues

| Issue | Cause | Solution |
|-------|-------|----------|
| "Cursor position out of bounds" | Position exceeds content length | Check row/col against content |
| "Selection validation failed" | Selection end before start | Ensure `[start_row, start_col, end_row, end_col]` order |
| "Unknown command" | Command not registered | Check command exists in Helix keymap |
| "Solution did not complete" | Commands don't reach target, or they end with a wide selection and the target is a `cursor_position` | Test commands manually in Helix; use a `selection` target if the selection is wider than one character |

---

## File structure

```
scenarios/
└── en/
    ├── basic/        # delete, insert, replace
    ├── clipboard/    # yank, paste, undo and redo
    ├── editing/      # surround, join, comments, indentation, Insert-mode keys
    ├── macros/
    ├── movement/     # motions, find and till, goto, view commands
    ├── registers/
    ├── repeat/
    ├── search/
    ├── selection/    # text objects, Select mode, multiple cursors
    └── writing/      # Markdown editing

quests/
└── en/
    └── daily.toml
```

---

## Additional resources

- [Helix keybindings reference](HELIX_KEYBINDINGS.md)
- [Official Helix keymap](https://docs.helix-editor.com/keymap.html)
