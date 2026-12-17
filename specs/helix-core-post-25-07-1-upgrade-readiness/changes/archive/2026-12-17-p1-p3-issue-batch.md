---
aliases:
  - Simulator Fidelity for Multi-Cursor, Counts, Text Objects, Comments and Differential CI (delta)
tags:
  - sdd
  - delta
  - helix-core
  - input
created: 2026-12-17
status: implemented
related:
  - "[[helix-core-post-25-07-1-upgrade-readiness/spec]]"
  - "[[constitution]]"
---

# Delta: Simulator Fidelity for Multi-Cursor, Counts, Text Objects, Comments and Differential CI

> [!info] Change
> **Issues**: #714, #715, #716, #717, #673, #671, #725. Merged into [[helix-core-post-25-07-1-upgrade-readiness/spec]] on 2026-12-17.

## ADDED

### FR-067

WHEN `gh`, `gs`, `]p` or `[p` runs THE SIMULATOR SHALL apply it to every selection range, as hx 25.07.1 does; no cursor is dropped.

**Priority**: must

### FR-068

WHEN `]p` or `[p` runs from a point cursor THE SIMULATOR SHALL treat it as a one-grapheme block cursor, so the `[p` selection includes the grapheme under the cursor. The targets of `paragraph_prev_001` and `paragraph_prev_002` describe that range.

**Priority**: must

### FR-069

`m i m` and `m a m` (closest surrounding pair) SHALL be reachable from the keyboard.

**Priority**: must

### FR-070

A count typed before a command SHALL never cancel it or leak the following keys into other commands. It is kept through one leader (`g`, `m`, `[`, `]`), carried as a typed value, and applied or ignored per FR-025. Counted text objects and counted surround run once (known divergence: hx passes the count on).

**Priority**: must

### FR-071

`Ctrl-c` SHALL toggle comments with the first configured line-comment token of the scenario language (`//` for Rust, `#` for Python), and `//` when the language has none (known divergence: the helix-core 25.07.1 default comment token is `#`). Block-comment tokens, which Markdown needs, remain out of scope and are a separate follow-up. A bundled Python comment scenario covers it.

**Priority**: must

### Acceptance criteria

```
GIVEN two cursors on two lines
WHEN g h then d is pressed
THEN the first character of both lines is deleted

GIVEN the document "ab cd"
WHEN e y 2 p is pressed
THEN the text is "ababab cd" with selection [2,6), and one u restores "ab cd"

GIVEN the cursor inside "f(abcd)"
WHEN m i m then d is pressed
THEN the text is "f()"
```

## MODIFIED

### FR-025 (count table)

**Old:** `Ignore` applies it once (..., `~`, ..., `.`, `Q`, `q`, ...); ... `n`/`N` and similar, including `p`/`P`/`R`, stay `Repeat`. A count SHALL be accepted by the input layer before `y`, `r`, `v`, `i`, `a`, `I`, `A` and `C`.

**New:** `.` and `q` are `Repeat`; `Q` and `~` are `Ignore`; `p`, `P` and `R` are `Native`: the value is repeated count times inside one transaction (one undo step), as hx does. The other entries are unchanged. The input layer accepts a count before every command (FR-070).

### FR-066

**Old:** A count before `.` stays ignored (known divergence of [[module-layering-and-typed-commands/spec]]) and is out of scope here.

**New:** A count before `.` repeats the replay count times. A replay writes registers as if no register had been selected: it uses the default register `"`, also when the original command named one.

### FR-040

**Old:** a dev-only example `examples/hx_differential.rs` replays every case in a local `hx` through tmux and reports drift against the table.

**New:** the same, and it also replays the canonical solution of every bundled scenario with a point setup and compares text and selection with the simulator; other setups are reported as skipped. Known differences are listed in an allowlist with id, reason and issue; an unexplained difference or a stale entry fails. A CI workflow runs it with a checksum-pinned `hx` 25.07.1 on changes to the simulator, input, scenarios or the tool, weekly and on demand. It is not a required check.

## REMOVED

None.


## Deviations

- #671: the `//` fallback differs from the helix-core default `#`; block-comment tokens are not supported (follow-up #736).
- #716: counted text objects and surround run once (follow-up #737). A count before a register prefix is dropped, which matches hx.
- Divergences found during this batch and left open: `c` on an empty line (#734), `_` (#742), `m m` inside a pair (#743).
