---
aliases:
  - Surround Add Overlap, Comment Pair on Whitespace, Register Counts (delta)
tags:
  - sdd
  - delta
  - helix-core
created: 2026-12-22
status: implemented
related:
  - "[[helix-core-post-25-07-1-upgrade-readiness/spec]]"
  - "[[constitution]]"
---

# Delta: Surround Add Overlap, Comment Pair on Whitespace, Register Counts

> [!info] Change
> Merged into [[helix-core-post-25-07-1-upgrade-readiness/spec]] on 2026-12-22.
> **Issues**: #769, #770, #772. Reference: `hx` 25.07.1, empty configuration.

## ADDED

### FR-076 (#769)

WHEN `ms<char>` runs THE SIMULATOR SHALL first widen every selection range to whole graphemes and merge ranges that then overlap, and only then build the changes. It SHALL NOT panic or damage the text, whatever the ranges. Each remaining range is surrounded once (regex-selection FR-107 and FR-027 unchanged).

**Priority**: must

```
GIVEN the text "e" + U+0301 with two empty selections, at 0 and 1
WHEN m s U+00E9 is pressed
THEN the text is U+00E9 + "e" + U+0301 + U+00E9, with one selection
```

The minimal input is added to the proptest regressions.

## MODIFIED

In the spec, the #770 requirement is FR-077 (FR-025 points to it).

### FR-073 (#772)

**Old** (residual differences): "a search position on whitespace inside a comment, where `hx` often finds no pair and the simulator pairs the brackets (`// (ab cd) ef`, `mim d` on `b`: `hx` deletes `b`, the simulator empties the parentheses; tracked in #772)".

**New** (rule added to the "Search position in a comment's text" case), WHEN the search position is on whitespace in comment text. The *ending pair* closes on the last non-whitespace character of that text; its opener is that closer's partner, and it exists only WHEN the first non-whitespace character is the same opener. A bracket closer with no partner takes the first character as its opener (ASCII brackets).

- Comment text excludes delimiters and the doc marker in `rs` (as in the FR-073 table). In `py`, `hx` counts `#` as part of the text, so no pair qualifies.
- The two end characters decide, not the nesting around the position: in `// (a) (b c)` the ending pair is `(b c)`.
- Plain comments (`//`, `/* */`): `mim`, `mam`, `mdm` and `mrm` SHALL use only the ending pair, WHEN it encloses the range and no count above 1 is given; otherwise they change nothing. `mm` goes to its closer from any such position in a `//` comment, but in `/* */` only from inside the pair, and otherwise stays.
- Doc comments (`///`, `//!`, `/** */`, `/*! */`): the ending pair SHALL be used WHEN it encloses the range and no count above 1 is given, and otherwise the usual nesting lookup. `mm` takes the ending pair only from inside it, and otherwise the nesting lookup.

| Text | Keys (cursor) | Result |
|---|---|---|
| `// (ab cd) ef` | `mim d` (on `b`) | `// (a cd) ef` |
| `// (ab cd) ef` | `mm` (on the inner space) | cursor stays |
| `// (ab cd)` | `mim d` (on `b`) | `// ()` |
| `// ((ab cd) e)` | `mim d` (on `b`) | `// ()` |
| `# (ab cd)` (`py`) | `mim d` (on `b`) | `# (a cd)` |
| `// (a) (b c)` | `mim d` (on `b`) | `// (a) ()` |
| `// (a) x (b)` | `mm` (on the space before `x`) | cursor on the last `)` |
| `// (ab cd) )` | `mim d` (on `b`) | `// ()` |
| `/// see (ab cd)` | `mim d` (on `b`) | `/// see ()` |

**New** (residual differences):

- Positions where `hx` hangs (for example the first inner space of `/* (a b) */`) keep the current simulator behavior and have no golden.
- In plain comments, WHEN the ending pair does not enclose the range (`// (a b) (c)`, `mim` on `a`), `hx` goes on to the surrounding code pair and the simulator changes nothing.
- In plain comments with a count above 1, `hx` goes on into the code (`// ((ab cd))`, `2mim d` on `b` empties the body of the enclosing `fn f() {}`; `// (x (ab cd))`, `2mdm` deletes the body braces) and the simulator does nothing.
- In doc comments, `mm` from outside the ending pair (`/// (a) x (b)`, on the space before `x`) stays; not verified against `hx`.

### FR-025 and FR-070 (#770)

**Old** (FR-025): "a count typed around a register prefix is lost by keyboard input, known limitation #770".

**New**: A count typed after the register name (`"a2c`, `"a2p`) SHALL reach the register command, which applies or ignores it by its FR-025 `CountBehavior` (`"a3p` pastes three times in one undo step, `"a2d` equals `"ad`), and the keys after it SHALL NOT be cancelled or leak (FR-070). A count typed before the register prefix (`2"ac`, `2"ap`) SHALL be dropped, as `hx` 25.07.1 does; `2"a3p` pastes three times.

The command string of a counted register command SHALL be spelled as it is typed (`"a3p`, `"a3c`). A leading count stays accepted as an alias on a string that has no count after the name (`2"ap` displays as `"a2p`) and is dropped WHEN both are given (`2"a3p`). This alias concerns command strings only; keyboard input still drops a count before the prefix.

**Priority**: must

## REMOVED

None.

## Deviations

- The `#770` count is carried by the repeating `RegisterOp` variants; the public register paste and replace functions gain a `count` argument (breaking).
- `grammar` keeps its own register parsing (layering rule).
- #772 follows `hx` (the two end characters decide), not the first wording "a pair wrapping the whole comment text".
- #770 follows `hx` for a count before the register, not the issue.
- Residuals and follow-ups: #778, #779, #780, #781, #782.

> [!info] Correction to #770
> The issue expects the count before the register to apply too; that is wrong for `hx` 25.07.1. Observed with an empty configuration (a05c151): on a selected whole line `2"ac` opens one line and `2"ap` pastes once, while `"a2c` opens two and `"a2p` pastes twice. `helix-term` `ui/editor.rs` `command_mode` clears `editor.count` once `"` has run.
