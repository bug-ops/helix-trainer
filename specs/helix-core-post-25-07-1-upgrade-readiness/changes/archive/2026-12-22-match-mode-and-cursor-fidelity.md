---
aliases:
  - Multi-Range Match Mode, Delimiter Lookup, Dot Indent and End-of-Document (delta)
tags:
  - sdd
  - delta
  - helix
created: 2026-12-22
status: implemented
related:
  - "[[helix-core-post-25-07-1-upgrade-readiness/spec]]"
  - "[[constitution]]"
---

# Delta: Multi-Range Match Mode, Delimiter Lookup, Dot Indent and End-of-Document

> [!info] Change
> Merged into [[helix-core-post-25-07-1-upgrade-readiness/spec]] on 2026-12-22.
> **Issues**: #757, #758, #759, #760, #761, #762. Reference behavior: `hx` 25.07.1 with an empty configuration, probed on 2026-12-22. Tests assert text and selection.

## ADDED

### FR-072 (#757)

`mi`, `ma`, `md` and `mr` (every object, counted forms included) SHALL apply to every selection range, as `hx` does.

- `mi` and `ma` SHALL map each range on its own; a range with no matching object stays unchanged and no range is dropped. Ranges that then overlap are merged.
- `md` and `mr` SHALL be atomic: WHEN any range has no surrounding pair, or two ranges resolve to the same pair position, THE SIMULATOR SHALL report an error and leave text and selection unchanged. Macro recording and replay carry on as in FR-070.

**Priority**: must

### FR-073 (#758)

The closest-pair lookup (`mm`, `mim`, `mam`, and the `m` object of `md`/`mr`) SHALL emulate the common syntax-tree cases of `hx` with a lexical scan per language, without a syntax tree or a new dependency. Explicit-character forms (`md(`, `mi"`) are plaintext in `hx` and do not change. Of the other `helix-core` `BRACKETS` pairs (`‘’`, `“”`, `«»`, `「」`, `（）`), `hx` with a syntax tree knows none for `mim`, `mam` and the `m` object of `md`/`mr`, in any language, and these SHALL NOT pair them. Only `mm` with the cursor on one of them in `md` SHALL go to its partner within the paragraph (the lines between blank lines), except inside a backtick code span. In `rs` and `py`, comments included, `mm` SHALL NOT pair them.

| Case | Required result |
|---|---|
| `rs`/`py` string literal, cursor on a quote or anywhere in the content (brackets included); escapes and multi-line strings | the quotes are the pair: `mm` goes to the closing quote, from the closing quote to the opening one; `mim` selects the content, `mam` the literal, except from the closing quote, where `mim`, `mam` and `mdm` act on the pair enclosing the literal |
| Brackets inside a string or comment, seen from code | skipped |
| `rs` raw strings and char literals; lifetimes | no quote pair; raw string content is ignored |
| Search position in a comment's text (the position is the cursor for `mm`, the position after the range's last character for `mim`, `mam`, `mdm`, `mrm`). `rs` line comments: start+2 <= position < end; `rs` block comments: start+2 <= position < end-2; `///` and `//!` include their trailing newline, `////` and `/** */` do not. In `///`, `//!`, `/**` and `/*!` comments the doc marker (third character) is not comment text. `py`: start < position < end | brackets and quotes inside the comment pair among themselves; with none, nothing changes, even inside a `{}` body. Elsewhere, including anywhere on the `//`, `/*` and `*/` delimiters and on the `rs` doc marker (and, for `mim`/`mam`/`mdm`/`mrm` in `py`, on the first `#`), the surrounding code is used; so is a range ending on the last character (`// a b` in a `{}` body, `j gl mim d` empties the body) |
| `rs` `<>` of a generic list (`Vec<u8>`, `a::<u8>()`, `impl<T>`, nested) | a pair; comparisons, shifts, `->` and `=>` are not |
| `rs`, `mm` only: cursor on the name or field path directly before `[` (`x[1]`, `a.x[1]`) | goes to the matching `]` |
| `md` | no string or comment lexing; `()[]{}<>`, `"`, `'` and backtick pair (`see (abc)` goes to `)`, `[a <b> c]` with the cursor on `b` goes to `>`) |
| Code outside every pair | nothing changes |

> [!warning] Residual differences (accepted, not tracked further)
> Correctness is claimed only for the cases above. The result can differ from `hx` for: unparsable or partially typed code (tree-sitter error recovery); `<>` written without spaces as a comparison, or inside macro token trees; Python triple-quoted, raw and f-strings and Python `<>`; Markdown emphasis, code blocks and injected languages; comment injections such as doc comments; strings inside format-style macros (`println!`, `format!`, `panic!`, `assert!`), where `hx` finds no quote pair and the simulator does; generic lists such as `Foo<-1>` and `Foo<{ 1 + 2 }>`, where `hx` pairs `<>` and the simulator does not; byte strings (`b"abc"`), where `hx` has no quote pair and the simulator does; quotes in comments that nest or interleave with apostrophes (`// it's 'a b' c`); `mm` on the first `#` of a Python comment, where `hx` jumps to a bracket inside the comment and the simulator stays put; a search position on whitespace inside a comment, where `hx` often finds no pair and the simulator pairs the brackets (`// (ab cd) ef`, `mim d` on `b`: `hx` deletes `b`, the simulator empties the parentheses); `mm` on a typographic or full-width bracket in an `md` paragraph that holds more than plain text (`He said: «a, b.»`, emphasis, links, other brackets) or in a code block, where `hx` stays or finds another bracket and the simulator goes to the partner; and in Rust doc comments, where `hx` goes to the partner and the simulator stays. These have no entry in `hx_known_divergences.toml`, which accepts scenario ids only.

**Priority**: should

### FR-074 (#759)

WHEN the indent of a new line is derived (FR-039: `o`, `O`, Enter, linewise `c`, and the `I`/`A` empty-line indent) in `rs` AND the last code token of the reference line is a field-access `.` AND the next non-blank, non-comment text starts with one of the continuing tokens below THE SIMULATOR SHALL indent one unit deeper than the line where the method chain starts. A line that already continues the chain (starts with `.`) therefore keeps its indent.

- Continuing tokens: a letter, `_` or digit (identifiers, keywords, numbers, and prefixed literals such as `b"s"`, `r#"s"#`, `b'a'`), or `(`, `&`, `*`, `!`, `-`, `|`, `<`, `::`, `.`.
- No extra indent when nothing follows, or when the next text starts with a plain string `"`, a `'` (char literal or label), `[`, `{`, `#`, `?`, `}`, `)` or `]`.
- `..` ranges, the float form `1.`, and a `.` inside a string or comment are not field accesses.
- `py` and `md` are unchanged.
- The `text_object_map_001` entry SHALL be removed from `hx_known_divergences.toml`.

**Priority**: must

### FR-075 (#761)

THE SIMULATOR SHALL place ranges at the end of the document as `hx` does.

- WHEN `v` is entered with an empty range past the final line break THE SIMULATOR SHALL widen it to the last grapheme (`a\n`, `j v d` gives `a`).
- WHILE in Select mode, a vertical motion onto the empty line after the final line break SHALL leave the range unchanged (`  <!-- a -->\n`, `l v j c @ Escape` gives ` @<!-- a -->\n`).
- WHILE in Select mode, a counted `j`/`k` SHALL move once by the whole count, not repeat single steps (an exception to the `Repeat` behavior of FR-025), so a count that reaches the empty line after the final line break leaves the range unchanged (`a\nb\n`, `v 2j`).
- Word motions SHALL stop where `hx` stops (`\nc\n\n`, `l l l w w c @ Escape` gives `\nc\n@\n`).
- Normal-mode motions that `hx` allows past the final line break (`a\n`, `j i @` gives `a\n@`) SHALL keep doing so; motions are not clamped globally.

**Priority**: must

## MODIFIED

### FR-025 (#762)

**Old**: `c`, `Alt-c` and `"<r>c` are `CountBehavior::Ignore` in every case.

**New**: the count is still ignored for the deletion, but WHEN `c`, `Alt-c` or `"<r>c` acts on a whole-line selection THE SIMULATOR SHALL pass the count to the line opening: `Nc` opens N lines per range with one cursor on each, as `NO` does (`a`/`b`/`c`, `x 2c @ Escape` gives `@`/`@`/`b`/`c`). On other selections the count stays ignored.

**Priority**: must

### FR-046 (#759, #760, #762)

**Old**: "`text_object_map_001` stays a known divergence for a different reason: hx indents the line opened after a line ending in an unfinished `.` (#759). Adjacent whole-line ranges are not merged as in hx (#760)".

**New**: WHEN the deletion of a linewise change makes ranges meet THE SIMULATOR SHALL merge them before opening lines, so adjacent whole-line ranges get one line (`fn f() {`, two empty lines, `}`, `j C c @ Escape` gives one `    @`). The count of FR-025 applies to each merged range. The indent follows FR-039 with FR-074.

**Priority**: must

### FR-043 (#758)

**Old**: the plaintext `()`, `[]`, `{}` lookup, with quotes, `<>` and brackets in strings "not emulated ... and tracked in #758".

**New**: the bracket or enclosing pair is chosen by FR-073; the collapse, Select-mode and multi-range behavior are unchanged.

**Priority**: must

### FR-070 (#757)

**Old**: "`md`, `mr`, `mi` and `ma` act on the primary range only (known limitation, #757); the trainer does not wait for `<to>` when `mr` finds no pair (#764)."

**New**: "`md`, `mr`, `mi` and `ma` act on every range (FR-072); the trainer does not wait for `<to>` when `mr` finds no pair (known limitation, #764)."

**Priority**: must

## REMOVED

None.

## Deviations

- FR-073: the first wording let `mim` and `mam` select the literal from either quote. `hx` selects the enclosing pair from the closing quote, and the implementation follows `hx` (found in critic review).

Approved by the team lead during implementation:

- FR-025: `c`, `Alt-c` and `"<r>c` are declared `Native` in the command registry. The keyboard cannot produce a count around a register prefix (known limitation, #770).
- FR-073: the comment, delimiter and typographic-bracket rows were narrowed to what live `hx` does; the whitespace-in-comment difference is tracked in #772.
- FR-074: residual differences on broken code are recorded in the spec.
