---
aliases:
  - View Follows the Panel, Match and Edit Fidelity (delta)
tags:
  - sdd
  - delta
  - helix-core
  - viewport
created: 2026-12-23
status: implemented
related:
  - "[[helix-core-post-25-07-1-upgrade-readiness/spec]]"
  - "[[constitution]]"
---

# Delta: View Follows the Panel, Match and Edit Fidelity

> [!info] Change
> Merged into [[helix-core-post-25-07-1-upgrade-readiness/spec]] on 2026-12-23 (P2-P4 issue batch (#784, #788-#794, #799, #629, key arguments)).

The reference is `hx` 25.07.1 with an empty configuration; tests assert text and selection, and goldens come from `hx`, never from the simulator.

## ADDED

### FR-089 (#629)

THE view height and width SHALL follow the inner size of the editor panel on the Task and Arcade screens, recomputed after every state update (resize, reset and the next arcade scenario included), unless the scenario pins an axis. Without a UI the size is 24 rows by 80 columns. Fitting the view changes neither text, selection, action count nor completion, and is idempotent; a panel with no inner rows or columns keeps the last size.

**Priority**: must. Cases: every bundled solution completes at 80x24 (7 inner rows on Task, 6 in Arcade) and at 200x60.

### FR-090 (#629, #785)

A scenario MAY pin its view in `[scenarios.metadata.view]`: `rows`, `cols` (both non-zero) and `target` (`top`, `center`, `bottom`, `middle`); unknown keys are a load error. `top`, `center` and `bottom` need `rows`; `middle` needs `cols`. A target alignment holds when the view equals "align at the current cursor, then keep the cursor in view". The 6 scenarios of `scroll.toml` and both of `view.toml` are pinned at 24 rows. A bundled scenario whose solution uses `Ctrl-d/u/f/b`, `zj`, `zk`, `zz`, `zt` or `zb` SHALL pin `rows`; one that uses `zm` SHALL pin `cols`.

**Priority**: must

### FR-091 (#784)

THE editor panels SHALL draw the simulator view, not a window derived from the cursor, with one function for both axes and both panels. With panel extent `h`, view extent `H`, view start `top` and cursor offset `r` in the view: WHEN `h >= H` the panel draws `H` rows from `top` and leaves the rest blank; WHEN `h < H` it draws `h` rows from `top + r * (H - h) / (H - 1)`. The view is not clamped to the content, so blank rows can follow the last line, as in `hx`. A cursor inside the view is drawn whenever `h >= 1`, and no more than `H` rows are drawn. WHERE a scenario names no `view.target` AND the target primary cursor is outside the simulator view, THE Target panel SHALL draw that view after keeping the target cursor in view (FR-064, FR-092).

**Priority**: must. Cases: a pinned scenario at 80x24; an unpinned one with 13 or more inner rows; property test of the window function.

### FR-092 (#799)

THE horizontal view SHALL be measured in display cells, keep the cursor with a scrolloff of 5 as `hx` does, and center it for `zm` (left = cursor cell - width / 2). The panel draws a tab as spaces to its tab stop.

**Priority**: must

### FR-093 (#788)

WHEN a simulator is built from a snapshot THE view SHALL already contain the cursor as FR-064 requires. Golden: cursor `[40,5]`, `zk` gives `[39,0]`.

**Priority**: must

### FR-094 (#789)

`a`, `` ` ``, ``Alt-` ``, `K` and `Alt-K` on a point cursor SHALL act on the whole grapheme under it, as FR-079 does; after `a` the cursor is at the end of the covered grapheme.

**Priority**: must. Cases: `e`+U+0301+`x` with `a Z Escape` gives the accented `e`, `Z`, `x`; `` ` `` on `ABC` gives `aBC`; `K a Enter` on `abc` keeps the selection.

### FR-095 (#790)

In Select mode a goto motion SHALL extend every range to its new head before ranges merge. Golden: `ab\ncd\nef`, `C v g e d` gives `f`.

**Priority**: must

### FR-096 (#791)

`Alt-x` SHALL shrink every range to line bounds separately, as `hx` `shrink_to_line_bounds`: a range within one line is unchanged, partial first and last lines of a longer range are dropped, and direction is kept. The `Alt-x` scenario is missing and tracked by #807.

**Priority**: must

### FR-097 (#793)

THE document line ending SHALL be detected once when the simulator is built and kept, also after all text is deleted; a text with no line break gets LF on every platform. Golden: `a\r\n`, `x d o b Escape` gives `\r\nb`.

**Priority**: must

### FR-098 (key arguments, #797)

`f`, `t`, `F`, `T` SHALL accept `Enter` (the line ending, CRLF included) and `Tab`, with counts, as `hx` does. A line-ending find does not become the `Alt-.` target; a tab find does.

**Priority**: should

| Document | Keys | Result |
|---|---|---|
| `abcd\nef\ngh` | `f Enter d` | `ef\ngh` |
| `abcd\nef\ngh` | `t Enter d` | `\nef\ngh` |
| `abcd\nef\ngh` | `2 f Enter d` | `gh` |
| `abcd\nef\ngh` | `j l F Enter d` | `abcd\ngh` |
| `abcd\nef\ngh` | `j l T Enter d` | `abcd\n\ngh` |
| `abcd\nef` | `j f Enter d` | `abcd\nf` |
| `ab\tcd\nef` | `f Tab d` | `cd\nef` |
| `abcxc\nefc` | `f c f Enter Alt-. d` | `abcxc` |

## MODIFIED

### FR-059 (#794)

**New** (added rule, `rs`): for a statement on one line, outside brackets opened on that line, Insert-mode `Tab` moves each cursor by its position: inside a word to the word end; in `use` or `let` before the right-hand side to after `;`; past the first token of the right-hand side to before `;`; in an expression statement or bare words to the end of the expression, before a `;` or ` {` at depth 0, else the line end; bare words inside a block, with the cursor between words, go past the closing `}` instead (`foo bar`), and at top level to the line end. When the innermost bracket is a `{` of an earlier line, this rule runs before the enclosing-closer rule. Statements over several lines and nested operands stay different from `hx` (they need a syntax tree).

| Text | Cursor column, then where `Tab` goes |
|---|---|
| `use a::b;` | 3: after `;` |
| `let sum = a + b;` | 9: after `;`; 11: after `b` |
| `foo() {}` | 3: after `()`; 5: after `{}` |
| `x += 1; {}` | 1: after `1` |

### FR-064 (#541, #629, #784)

**Old**: "a fixed 24-row view (user decision D-541 = B: ...; the rendered terminal height is NOT used and no real-height input exists)".

**New** (user decision, reverses D-541 = B): the view size is that of FR-089 and FR-090 and the panel draws it (FR-091, FR-092). The scroll port and `ensure_cursor_in_view` are unchanged and apply to any height. `zm` moves the horizontal view.

### Section 3.8.8

**New**: `H` is the view height of FR-089/FR-090, not the constant 24; the half page is `H/2` and the page is `H`. Below 12 inner rows `zt`, `zz` and `zb` give one position and from 13 rows three, which is what `hx` does in a view that small. Because nothing is clamped, at 80x24 some bundled scenarios (9 of 191 on the Task screen, 14 in Arcade) show blank rows below the text while earlier lines are hidden. In `scroll_page_up_clamp_001`, pinned at 24 rows, the view starts with line 3 at the top; its description and hints say the view can scroll up only two lines and the cursor goes to the bottom margin of the page, column 0.

### Section 3.8.4, rows "Viewport"

**Old**: horizontal view not modeled; paging by the rendered height is the open follow-up #629.

**New**: soft-wrap, jumplist and picker centering stay unmodeled. Horizontal follow and `zm` are modeled (FR-092), and #629 is closed by FR-089.

### FR-073 (#792)

**New** rules (they replace the matching parts of the case table and the doc-comment rules):

1. From text in a plain comment `mm` goes to the closer of the next pair in that comment (cases 1 and 4; this reverses item 2 of #774, user decision: follow `hx`).
2. In prose a quote matches the nearest earlier same quote among its siblings, else the nearest later one (cases 2, 11, 12).
3. In a fence without a grammar nothing encloses a position on a word; from punctuation the lookup takes the next closer, as `hx` does (`(b, c)`, `mdm` on `b`, where the search position is the comma). In a Rust fence a `)` follows the same rule as `hx` (cases 5, 6); a fence closes only on a mark at least as long as the one that opened it (case 7).
4. `<letter` is an HTML tag only when it really forms one (case 10).
5. Brackets inside strings of a Rust fence are masked, as in unfenced Rust (case 13).
6. `[..]` and `<..>` inside a link destination are not inline nodes (case 14).

**Residual** (needs a syntax tree): cases 3, 8 and 9 of #792. The number of differences in a random `mm`/`mim` differential against `hx` does not grow.

### Section 12 deviations (#629, #722, #774, #782)

**New**: #629 is implemented (FR-089). The `Tab` residual of #722 narrows to statements over several lines and nested operands. The `mm` on `x[1]` cases of #774 now follow `hx` (FR-073 rule 1). The #782 residuals narrow to cases 3, 8 and 9 of #792.

## REMOVED

None.

## Deviations

- FR-059: `Tab` stops at the end of a list item inside a block instead of treating it as a statement.
- FR-073: of nested links the outermost one wins.
- Before the first action the view is that of a just-opened file (FR-089).
- Residuals: #809, #810, #811, #812, #814.
