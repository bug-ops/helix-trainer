---
aliases:
  - Counts in Match Mode, Enclosing-Pair Jump, Empty-Line Change and Block Comments (delta)
tags:
  - sdd
  - delta
  - helix
created: 2026-12-21
status: implemented
related:
  - "[[helix-core-post-25-07-1-upgrade-readiness/spec]]"
  - "[[constitution]]"
---

# Delta: Counts in Match Mode, Enclosing-Pair Jump, Empty-Line Change and Block Comments

> [!info] Change
> **Issues**: #737, #743, #734, #736, #742. Merged into [[helix-core-post-25-07-1-upgrade-readiness/spec]] on 2026-12-22.

## MODIFIED

### FR-016 (#742)

**Old**: "`%` then `x` SHALL keep the whole buffer selected. `X`".

**New**: "`%` then `x` SHALL keep the whole buffer selected; a point cursor on an empty line already covers that whole line, so `x` there takes the next line too, as hx (#742). `X`".

**Priority**: must

### FR-070 (#737)

**Old**: "Counted text objects and counted surround run once (known divergence: hx passes the count on)."

**New**: A count typed before a command SHALL never cancel it or leak the following keys into other commands. It is kept through one leader (`g`, `m`, `[`, `]`) and through the whole match-mode chain (`2mi(`, `2ma(`, `2mim`, `2md(`, `2mr([`), carried as a typed non-zero value, and applied or ignored per FR-025. For `mi`, `ma`, `md` and `mr` a surrounding-pair lookup takes the Nth enclosing pair, as hx 25.07.1; `ms`, `mm` and the `w`/`W` text objects ignore the count. WHEN `md` or `mr` finds no such pair THE SIMULATOR SHALL report an error and leave text and selection unchanged, and macro recording and replay SHALL carry on past these two errors, as hx; `mi` and `ma` keep the selection silently. A counted surround or text object advances quests and FSRS cards as the uncounted command. `md`, `mr`, `mi` and `ma` act on the primary range only (known limitation, #757); the trainer does not wait for `<to>` when `mr` finds no pair (#764).

**Priority**: must

### FR-043 (#743)

**Old**: "WHEN `mm` runs THE SIMULATOR SHALL take the character under the head's block cursor (not the character before the head) as the bracket to match, and SHALL collapse onto the matching bracket as hx `match_brackets` does".

**New**: WHEN `mm` runs THE SIMULATOR SHALL take the character under the head's block cursor (not the character before the head) as the bracket to match, and SHALL collapse onto the matching bracket as hx `match_brackets` does. WHEN that character is not a bracket and the cursor is inside a pair it SHALL move to the closing bracket of the innermost enclosing `()`, `[]` or `{}` pair (in Select mode the selection extends, FR-036); outside every pair nothing changes. This applies to every range. The lookup is plaintext because the simulator has no syntax tree: around quotes, `<>` and brackets inside strings the result can differ from hx (for example `mm` inside `"abc"` or `Vec<u8>`), and `mim`/`mam` skip quotes. These differences are not emulated, have no scenario-level entry in `hx_known_divergences.toml`, and are tracked in #758

**Priority**: must

### FR-046 (#734)

**Old**: "WHEN `c` runs on a whole-line selection (one that covers the line ending) ...".

**New**: WHEN `c` runs on a whole-line selection (one that covers the line ending) THE SIMULATOR SHALL keep the line break and enter Insert on an empty line indented by the FR-039 rule. A point cursor on an empty line covers its line ending, so it is such a selection (`c @ Escape` inside a block gives `    @`); `Alt-c` follows the same rule. `text_object_map_001` stays a known divergence for a different reason: hx indents the line opened after a line ending in an unfinished `.` (#759). Adjacent whole-line ranges are not merged as in hx (#760)

**Priority**: must

### FR-071 (#736)

**Old**: "`Ctrl-c` SHALL toggle comments with the first configured line-comment token of the scenario language (`//` for Rust, `#` for Python), and `//` when the language has none (...). Block-comment tokens, which Markdown needs, remain out of scope and are a separate follow-up."

**New**: The language rules (FR-028, one language table) SHALL also carry block-comment tokens (`rs`: `/* */` and the doc forms hx 25.07.1 lists; `md`: `<!-- -->`; `py`: none). `Ctrl-c` SHALL choose between line and block toggling as hx 25.07.1 `toggle_comments` does: a language with line tokens only toggles line comments; `md` (block tokens only) wraps and unwraps in `<!-- -->`; in `rs`, text already wrapped in block comments is uncommented through the block tokens and other text is toggled with `//`. The `//` fallback applies only where a language has neither kind. Text and selection are verified against hx. The `#` versus `//` default-token divergence stays as recorded (helix-core 25.07.1 defaults to `#`). A bundled Python comment scenario covers it.

**Priority**: must

## Deviations

- FR-016: added during implementation; `x` on an empty line was needed for #742.
- FR-043: residual differences are recorded in the spec and #758, not in `hx_known_divergences.toml` (it accepts scenario ids only).
- FR-046: four of the five divergences are removed; `text_object_map_001` stays (#759).
- FR-070: the missing-pair error is for `md`/`mr` only; the commands stay primary-range only (#757).
