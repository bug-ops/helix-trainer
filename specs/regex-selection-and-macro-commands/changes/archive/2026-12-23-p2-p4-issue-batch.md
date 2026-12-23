---
aliases:
  - Key-Level Macros, Argument Keys and AltGr (delta)
tags:
  - sdd
  - delta
  - macros
  - input
created: 2026-12-23
status: implemented
related:
  - "[[regex-selection-and-macro-commands/spec]]"
  - "[[constitution]]"
---

# Delta: Key-Level Macros, Argument Keys and AltGr

> [!info] Change
> Merged into [[regex-selection-and-macro-commands/spec]] on 2026-12-23 (P2-P4 issue batch (#795, #796, #797)).

The reference is `hx` 25.07.1 with an empty configuration.

## ADDED

### FR-138 (#795)

A register SHALL hold text only; a macro is key text in the `hx` format: `<esc>`, `<ret>`, `<A-s>`, `<lt>`, `<gt>`, `<minus>`, `<space>`, one bare character for each plain key. `parse(encode(keys))` SHALL return the same keys for every recordable key.

**Priority**: must. Cases: `"@p` after recording pastes `x<A-s>i<lt><minus><gt><space>x<esc>`; yanked `xd` runs with `"aq`.

### FR-139 (#795)

THE recorder SHALL record the keys of every executed player action: optional `"<reg>`, count digits, then the key text. A prompt is its key, the pattern and `Enter`; `:goto N` is typed out with `Enter`; a `'\n'` argument is `Enter`, a `'\t'` argument is `Tab`. It records one entry per action (`3x` stays `3x`, `.` stays `.`), only when recording was on before and after the action, and never `q`. A failed command is recorded too, except one refused with `DocumentTooLarge`.

**Priority**: must

### FR-140 (#795)

WHEN a replay runs THE SYSTEM SHALL read the register as paste does (anything but exactly one value does nothing), parse the text, check the budget of FR-132, then feed one key state machine for all repetitions, or the Insert-mode key handling while in Insert mode, with the argument-key rule of FR-122. A failing step does not stop the replay and its error is dropped: a replay that started returns success and counts as one action, and completion is checked after it. An error is returned only for a refusal that leaves the text unchanged: unreadable key text (`InvalidMacro`), over budget, or `DocumentTooLarge` (stops and rolls back). WHEN `<from>` of `mr` has no surrounding pair during a replay THE SYSTEM SHALL leave the pending state, as FR-137 does for typed input. Unmodified arrow keys in the text move as `h`, `j`, `k`, `l`, whatever `enable_arrow_keys_in_normal_mode` says.

**Priority**: must. Cases: a replay with a failing step raises the action count by one and a reached target completes the scenario; an unmatched `<` or `>` or an unknown key name runs nothing.

## MODIFIED

### FR-005 to FR-007 (#795)

**Old**: `Q` records "successfully-executed commands"; `q` replays "every stored command through `execute_command_any_mode`", bounded by `MAX_MACRO_DEPTH`.

**New**: `Q` records keys (FR-139) and on the second `Q` overwrites the register with their text (FR-138), even when empty; `q` replays that text (FR-140). `q` stays one action and is ignored while recording; `q` and `Q` inside a replay do nothing.

### FR-127

**Old**: "Recording is bounded only by the session action limit (`MAX_USER_ACTIONS`), because every recorded command is an executed user action."

**New**: there is still no recorder cap. A failed command is recorded and is not a user action, so a recording is bounded only by what the player types; the replay budget bounds what runs.

### FR-129

**Old**: the invariant applies to "a stored macro" of commands.

**New**: it applies to the stored key text: a recording that ends in Insert mode is closed the same way, for any length.

### FR-132 (#672)

**Old**: the budget counts "macro length times the count of the key", in recorded actions.

**New**: The limit of 10,000 applies twice. Before anything is replayed, the number of keys times the count must not exceed it. While the replay runs, every executed step counts: each repetition of a counted command that repeats, and each step of the Insert session a `.` replays; a command that takes its count itself (`999G`) is one step. WHEN either limit is exceeded THE SYSTEM SHALL report `ReplayBudgetExceeded` and leave text, selection, mode, registers and undo history as they were.

At merge the FR-132 statement that a replayed `.` and a counted command are one action each is removed.

### FR-133 (#619)

**Old**: "A macro is stored as recorded commands, not key text."

**New**: a macro is stored as key text (FR-138).

### FR-135 (#619)

**New**: WHEN register `<r>` is empty or holds several values THE SYSTEM SHALL treat `"<r>q` as a no-op. Any single text value runs as keys.

### FR-136 (#620)

**Old**: "a macro holds commands."

**New**: a macro holds keys. The `.` and macro recorders stay separate.

### FR-137 (#764)

**New**: the rule also applies during replay (FR-140).

### FR-101 (#487, #797)

**New**: the rule is about entering a pending state. WHILE the machine already waits for a character argument (`f`, `t`, `F`, `T`, `r`, register name, surround, text object) FR-122 applies.

### FR-122 (#509, #796, #797)

**New**: in an argument state any character key is the argument whatever its modifiers, without Ctrl and Alt (`r Ctrl-a` gives `a`, `f Alt-q` finds `q`); `Tab` and `Enter` are arguments of find (`f`, `t`, `F`, `T`) and replace (`r`) only, and in the other argument states they select nothing and end the pending state; every other key acts as `Escape`. `hx` also takes `Enter` (not `Tab`) as a surround-add character; `ms Enter` is not implemented and is left to a follow-up. In a prompt, plain characters and Ctrl+Alt (AltGr) characters are text, other chords are ignored, named keys pass. `f`, `t`, `F`, `T` with `Enter` find the line ending and with `Tab` find a tab (see [[helix-core-post-25-07-1-upgrade-readiness/changes/archive/2026-12-23-p2-p4-issue-batch]]); `r Tab` writes a tab. One AltGr predicate serves every input path.

## REMOVED

- Section 13 deviation "`"<r>p` does not paste a macro and yanked text does not run as one".
- Section 13 deviation "#764 applies to live input only".

## Deviations

- Macros hold canonical keys and replay without the custom keymap, so yanked key text has its stock meaning.
- Keys abandoned while recording (`mr(` on a miss, `f Escape`) are not recorded.
- A key sequence left open at the end of a replay is dropped.
- A step that fails in a replay shows no notice (`hx` shows it in the status line).
- Real AltGr input on a Windows console is not verified; tests use synthesized key events (#817).
- Follow-ups: #813, #815, #816.
