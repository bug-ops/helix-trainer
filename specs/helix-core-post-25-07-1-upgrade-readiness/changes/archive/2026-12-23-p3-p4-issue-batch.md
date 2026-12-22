---
aliases:
  - Graphemes, Pair Lookup, Counted gg and New Motions (delta)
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

# Delta: Graphemes, Pair Lookup, Counted gg and New Motions (delta)

> [!info] Change
> Merged into [[helix-core-post-25-07-1-upgrade-readiness/spec]] on 2026-12-23 (P3-P4 issue batch). The behavior reference is `hx` 25.07.1 with an empty configuration; tests assert text and selection.

## ADDED

### FR-078 (#779)

WHEN `s`, `S`, `K` or `Alt-K` installs a new selection THE SIMULATOR SHALL widen every range to whole graphemes and merge ranges that then overlap. A point cursor stays a point.

**Priority**: must. Cases: `s`/`S` with a pattern matching half of `e`+U+0301 and half of CRLF.

### FR-079 (#780)

WHEN `d`, `c`, `y` or `r` acts on a point cursor THE SIMULATOR SHALL act on the whole grapheme under it. A point at the end of the document has nothing to delete and stays a no-op.

**Priority**: must. Cases: combining mark (`d` on `e`+U+0301+`x` gives `x`), CRLF, emoji ZWJ sequence, end of document.

### FR-080 (#773)

WHEN `w`, `b`, `e`, `W`, `B` or `E` runs, counted and Select-mode forms included, THE SIMULATOR SHALL treat CRLF as one step and SHALL NOT split it or move past the final line break.

**Priority**: must

### FR-081 (#723)

AFTER `J` with several cursors every cursor SHALL be where `hx` leaves it. Golden: `3CJd` on `ab\n  cd\n  ef\n` gives `bcdef`.

**Priority**: must

### FR-082 (#721)

A counted `G` SHALL move without extending, also in Select mode. A counted `gg` SHALL extend in Select mode and SHALL stay distinguishable from `G` as a command: `2gg` is recorded and shown as `2gg`, not `2G`. Quest and card effects: [[arcade-gamification-session-fixes/changes/archive/2026-12-23-p3-p4-issue-batch]].

**Priority**: must

### FR-083 (#666, not reproducible)

`v C-d d` and `v j C-d d` SHALL be pinned by goldens, with and without a final line break (four cases). No behavior change: the issue compared different texts, because `hx` adds a final line break.

**Priority**: should

### FR-084 (#718)

`mdm`, `mrm`, `mim` and `mam` already work and SHALL be pinned by tests. `mi` and `ma` SHALL accept any character:

- a non-alphanumeric ASCII or non-ASCII character without a dedicated object selects by the nearest pair of that character, as plain text;
- an alphanumeric character without an object meaning is consumed and changes nothing, so no following key runs on its own;
- when no pair exists the range stays unchanged.

**Priority**: must

### FR-085 (#722)

Amends FR-059. WHEN Insert-mode `Tab` runs in `rs` at bracket depth 0 AND the first word of the line is not a Rust item keyword AND the cursor is inside that word (past its first character and before its end) THE SIMULATOR SHALL move to the end of that word. A cursor at the end of the word behaves as before. All other cases are unchanged. The first token of scenario 14 SHALL NOT jump to the end of the document.

**Priority**: must

### FR-086 (#720)

`(` and `)` SHALL rotate the primary selection backward and forward (`hx` `rotate_selections_backward`/`_forward`) with the count semantics of `hx`: `)` advances by the count and wraps around; `(` reads the count itself and saturates, wrapping only for a count below the number of selections, so a count of that number or more keeps the primary.

**Priority**: must

### FR-087 (#720)

`g.` SHALL go to the position of the last modification (`hx` `goto_last_modification`), extend in Select mode, and do nothing when there is no modification. The position belongs to the history entry, so after `u` the answer is the one of the restored state. Expected results are goldens taken from `hx`.

**Priority**: must

## MODIFIED

### FR-025 (#721, #720)

**Old**: `G` and `gg` are both `Native` and share the typed goto-line command.

**New**: `gg` with a count stays the registered command `gg` with `CountBehavior::Native`; only a counted `G` is the goto-line command. `)` is `Repeat`; `(` is `Native` (FR-086). `w`, `b`, `e`, `W`, `B` and `E` are `Native` (FR-080).

### FR-070 (#764)

**Old**: "the trainer does not wait for `<to>` when `mr` finds no pair (known limitation, #764)".

**New**: keyboard input checks the pair when `<from>` is typed, see [[regex-selection-and-macro-commands/changes/archive/2026-12-23-p3-p4-issue-batch]] FR-137. Macro replay keeps the residual recorded there.

### FR-073 (#777, #782)

The "Plain comments" and "Doc comments" rules of the whitespace paragraph, and the related residual bullets, are replaced by:

1. **Plain `//` comments in `rs`**: WHEN the comment's own pair does not enclose the range, or the count exceeds what the comment offers, THE SIMULATOR SHALL continue with the enclosing pairs of the surrounding code. This includes a range that runs from code into a comment (#777: `mim`, `mam`, `mdm`, `mrm` act on the body braces).
2. `py` comments do not continue into the code. Block comments keep the previous behavior (`hx` hangs on `/* (a b) (c) */`).
3. **Doc comments and `md`** (#782): the unit is the paragraph across consecutive lines; an empty `///` line ends it. WHEN the first and the last punctuation character of the unit form a pair THE SIMULATOR SHALL find that pair from any word or blank inside it; otherwise it finds nothing. A position past the last character finds nothing. A count of 2 finds nothing, except that WHEN text follows the block pair the same block pair is returned again, as `hx` does (`(bb) a`, `2mdm` gives `bb a`). Fenced code: fence lines pair with nothing; a `~~~` fence is closed only by its own mark; Rust fences have no `'` pairs and take string pairs from the Rust lexer; in a fence without a grammar only `mm` takes a quote from another line (the nearest earlier one first) and nothing encloses a cursor on a quote; an open fence reaches the next doc comment. A code span is its own unit with the backticks as its ends. A cursor on punctuation keeps the sibling matching used before.

The rows of the FR-073 case table stay required. Where rule 3 and an `md` row (for example `[a <b> c]`) seem to disagree, the recorded `hx` golden decides and the difference is recorded under Deviations. Rule 1 is delivered by #777, rule 3 by #782.

### Section 3.8.4, row "Named macro registers and a shared `.`/macro recorder" (#619, #620)

**Old**: "open, tracking only: #619 and #620".

**New**: named macro registers are specified in [[regex-selection-and-macro-commands/changes/archive/2026-12-23-p3-p4-issue-batch]]; the two recorders stay separate by decision (#620).

## REMOVED

Section 11 "Known limitations": the four entries for #778, #779, #780 and #781. They are resolved by FR-078, FR-079 and [[custom-helix-keymap-support/changes/archive/2026-12-23-p3-p4-issue-batch]] (#778). #781 (combining marks on the cursor line) is a rendering fix: the editor and the highlighter build one span per grapheme cluster, and a cursor or selection on any character of a cluster styles the whole cluster; columns are still counted in characters, so a tab before a combining mark does not shift styles.

## Deviations

- #629 is not implemented in this batch and stays open: it conflicts with the fixed 24-row view (D-541 = B, FR-064) and waits for a design. Row "Viewport" of 3.8.4 is unchanged.
- `Tab` in Insert mode still differs from `hx` outside the FR-085 case (`use a::b;`, inside `let sum = a + b;`); it needs a syntax tree.
- #773: `w`, `b`, `e`, `W`, `B`, `E` apply the count natively instead of repeating.
- #720: `(` does not repeat by the count as first planned; it saturates as `hx` (FR-086).
- #722: the rule applies only inside the word; "or at its end" regressed against `hx` and was dropped. With the cursor behind a first word `Tab` can still differ from `hx` (#794).
- #774: of the `mm` on `x[1]` cases only the Markdown one is pinned; `hx` contradicts the expected Python and Rust-comment results (#792).
- #782: a count of 2 returns the block pair again when text follows it (FR-073), and the Markdown pair syntax is a new internal case of the language rules.
- #782: remaining differences from `hx` in comments, generics, fences, tags, nested Markdown link labels and doc comments parted by code are tracked by #792.
