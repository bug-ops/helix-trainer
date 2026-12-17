//! Editor state snapshot for serialization and comparison.
//!
//! This module provides minimal types for capturing editor state:
//! - `EditorSnapshot`: Serializable snapshot of document and selection
//! - `EditorDisplay`: Zero-cost facade for UI rendering with row/col conversion
//!
//! These types exist to decouple serialization and UI concerns from the
//! helix-core primitives used internally by `HelixSimulator`.

use helix_core::graphemes::next_grapheme_boundary;
use helix_core::{Range, Rope, Selection};
use serde::{Deserialize, Serialize};

use crate::helix::{CursorRange, Pos};

/// Minimal serializable snapshot of editor state.
///
/// Used for:
/// - Scenario target state comparison
/// - Session state persistence (saves)
/// - Test assertions
///
/// There is always at least one selection, the primary index names one of them and
/// every offset lies within the content; [`EditorSnapshot::new`] and
/// deserialization reject anything else. The actual editor state lives in
/// `HelixSimulator` using helix-core primitives.
///
/// # Examples
///
/// ```
/// use helix_trainer::helix::{EditorSnapshot, SerializableRange, SnapshotError};
///
/// let snapshot = EditorSnapshot::new("ab".to_string(), vec![SerializableRange::new(0, 2)], 0)?;
/// assert_eq!(snapshot.primary(), SerializableRange::new(0, 2));
///
/// let empty = EditorSnapshot::new("ab".to_string(), Vec::new(), 0);
/// assert_eq!(empty, Err(SnapshotError::NoSelections));
/// # Ok::<(), SnapshotError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SnapshotWire")]
pub struct EditorSnapshot {
    content: String,
    selections: Vec<SerializableRange>,
    primary_idx: usize,
}

/// Why an [`EditorSnapshot`] could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SnapshotError {
    /// A snapshot needs at least one selection.
    #[error("a snapshot needs at least one selection")]
    NoSelections,

    /// The primary index names no selection.
    #[error("primary selection {primary} is out of range for {len} selections")]
    PrimaryOutOfRange {
        /// The rejected index.
        primary: usize,
        /// The number of selections.
        len: usize,
    },

    /// A selection end lies past the end of the content.
    #[error("selection offset {offset} exceeds the content length {len}")]
    OffsetOutOfBounds {
        /// The rejected char offset.
        offset: usize,
        /// The content length in chars.
        len: usize,
    },
}

#[derive(Deserialize)]
struct SnapshotWire {
    content: String,
    selections: Vec<SerializableRange>,
    primary_idx: usize,
}

impl TryFrom<SnapshotWire> for EditorSnapshot {
    type Error = SnapshotError;

    fn try_from(wire: SnapshotWire) -> Result<Self, Self::Error> {
        Self::new(wire.content, wire.selections, wire.primary_idx)
    }
}

/// Serializable representation of a `helix_core::Range`.
///
/// Stores anchor and head as char offsets (not row/col) for direct
/// compatibility with helix-core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializableRange {
    /// Anchor position (start of selection, fixed point)
    pub anchor: usize,
    /// Head position (cursor position, moves during selection)
    pub head: usize,
}

impl SerializableRange {
    /// Create a new range from anchor and head positions.
    #[inline]
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    /// Create a point selection (cursor with no selection).
    #[inline]
    pub fn point(pos: usize) -> Self {
        Self {
            anchor: pos,
            head: pos,
        }
    }

    /// Convert to `helix_core::Range`.
    #[inline]
    pub fn to_range(self) -> Range {
        Range::new(self.anchor, self.head)
    }

    /// Create from `helix_core::Range`.
    #[inline]
    pub fn from_range(range: &Range) -> Self {
        Self {
            anchor: range.anchor,
            head: range.head,
        }
    }

    /// Check if this is a point selection (no actual selection).
    #[inline]
    pub fn is_point(&self) -> bool {
        self.anchor == self.head
    }
}

impl EditorSnapshot {
    /// A snapshot of `content` with `selections`, of which `primary` is the primary one.
    ///
    /// # Errors
    ///
    /// [`SnapshotError`] if `selections` is empty, `primary` names none of them or an
    /// offset exceeds the content length in chars.
    pub fn new(
        content: String,
        selections: Vec<SerializableRange>,
        primary: usize,
    ) -> Result<Self, SnapshotError> {
        if selections.is_empty() {
            return Err(SnapshotError::NoSelections);
        }
        if primary >= selections.len() {
            return Err(SnapshotError::PrimaryOutOfRange {
                primary,
                len: selections.len(),
            });
        }
        let len = content.chars().count();
        if let Some(offset) = selections
            .iter()
            .flat_map(|range| [range.anchor, range.head])
            .find(|&offset| offset > len)
        {
            return Err(SnapshotError::OffsetOutOfBounds { offset, len });
        }
        Ok(Self {
            content,
            selections,
            primary_idx: primary,
        })
    }

    /// The document text.
    #[must_use]
    pub fn content(&self) -> &str {
        &self.content
    }

    /// All selections; never empty.
    #[must_use]
    pub fn selections(&self) -> &[SerializableRange] {
        &self.selections
    }

    /// The index of the primary selection within [`Self::selections`].
    #[must_use]
    pub fn primary_idx(&self) -> usize {
        self.primary_idx
    }

    /// The primary selection.
    #[must_use]
    pub fn primary(&self) -> SerializableRange {
        self.selections[self.primary_idx]
    }

    /// A snapshot with one selection, whose offsets the caller derived from `content`.
    fn single(content: String, range: SerializableRange) -> Self {
        Self {
            content,
            selections: vec![range],
            primary_idx: 0,
        }
    }

    /// Create from Rope and Selection (helix-core types).
    pub fn from_helix(doc: &Rope, selection: &Selection) -> Self {
        let content = doc.to_string();
        let selections: Vec<SerializableRange> = selection
            .ranges()
            .iter()
            .map(SerializableRange::from_range)
            .collect();
        let primary_idx = selection.primary_index();

        Self {
            content,
            selections,
            primary_idx,
        }
    }

    /// Convert selections to `helix_core::Selection`.
    #[must_use]
    pub fn to_helix_selection(&self) -> Selection {
        let ranges: Vec<Range> = self.selections.iter().map(|r| r.to_range()).collect();
        Selection::new(ranges.into(), self.primary_idx)
    }

    /// The char offset of the block cursor of the primary selection.
    ///
    /// This is where Helix draws the cursor (`helix_core::Range::cursor`): the head of a
    /// point or backward range, and the grapheme before the head of a forward one.
    #[must_use]
    pub fn block_cursor(&self) -> usize {
        let rope = Rope::from(self.content.as_str());
        self.primary().to_range().cursor(rope.slice(..))
    }

    /// Whether every selection is a point, so that as a target it names cursor positions.
    #[must_use]
    pub(crate) fn is_cursor_target(&self) -> bool {
        self.selections.iter().all(SerializableRange::is_point)
    }

    /// Check if content matches another snapshot (ignoring cursor/selection).
    #[inline]
    pub fn content_matches(&self, other: &EditorSnapshot) -> bool {
        self.content == other.content
    }

    /// Whether this state satisfies `target`: same content and matching selections.
    ///
    /// A target of points names block cursors: the block cursor of every compared range
    /// must be on one and the range must cover at most one grapheme. A single point
    /// compares the primary range only. Any other target compares all ranges as sets of
    /// ends, ignoring order and direction, so (anchor=27, head=12) equals a target
    /// written as (anchor=12, head=27).
    #[must_use]
    pub fn matches(&self, target: &EditorSnapshot) -> bool {
        if self.content != target.content {
            return false;
        }

        if target.is_cursor_target() {
            return self.cursors_match(target);
        }

        sorted_ends(&self.selections) == sorted_ends(&target.selections)
    }

    fn cursors_match(&self, target: &EditorSnapshot) -> bool {
        let rope = Rope::from(self.content.as_str());
        let text = rope.slice(..);
        let block_cursor_of_one_grapheme = |range: &SerializableRange| {
            let range = range.to_range();
            (range.is_empty() || next_grapheme_boundary(text, range.from()) == range.to())
                .then(|| range.cursor(text))
        };

        let compared = if target.selections.len() == 1 {
            std::slice::from_ref(&self.selections[self.primary_idx])
        } else {
            &self.selections
        };
        let Some(mut cursors) = compared
            .iter()
            .map(block_cursor_of_one_grapheme)
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let mut targets: Vec<usize> = target.selections.iter().map(|r| r.head).collect();
        cursors.sort_unstable();
        targets.sort_unstable();
        cursors == targets
    }
}

/// The `(from, to)` ends of every range, sorted.
pub(crate) fn sorted_ends(selections: &[SerializableRange]) -> Vec<(usize, usize)> {
    let mut ends: Vec<_> = selections
        .iter()
        .map(|r| (r.anchor.min(r.head), r.anchor.max(r.head)))
        .collect();
    ends.sort_unstable();
    ends
}

/// Normalized selection bounds for UI rendering.
///
/// Holds the document-ordered `start` and `end` positions of a selection, so
/// rendering needs no helix-core types and cannot confuse a row with a column.
///
/// # Examples
///
/// ```
/// use helix_trainer::helix::{Pos, SelectionBounds};
///
/// let bounds = SelectionBounds::new(Pos::new(1, 0), Pos::new(3, 5));
/// assert_eq!(bounds.start().row(), 1);
/// assert_eq!(bounds.end().col(), 5);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionBounds {
    start: Pos,
    end: Pos,
}

impl SelectionBounds {
    /// Bounds between `a` and `b`, ordered so that `start` never follows `end`.
    #[must_use]
    pub const fn new(a: Pos, b: Pos) -> Self {
        if a.row() < b.row() || (a.row() == b.row() && a.col() <= b.col()) {
            Self { start: a, end: b }
        } else {
            Self { start: b, end: a }
        }
    }

    /// Bounds of `range` in document order, whichever end is the cursor.
    #[must_use]
    pub fn from_range(range: CursorRange) -> Self {
        Self::new(range.anchor(), range.head())
    }

    /// The first position of the selection.
    #[must_use]
    pub const fn start(self) -> Pos {
        self.start
    }

    /// The last position of the selection.
    #[must_use]
    pub const fn end(self) -> Pos {
        self.end
    }
}

/// Zero-cost display facade for UI rendering.
///
/// Provides row/col conversion from char offsets without copying data.
/// Used only at the UI boundary for rendering cursor positions.
pub struct EditorDisplay<'a> {
    doc: &'a Rope,
    selection: &'a Selection,
}

impl<'a> EditorDisplay<'a> {
    /// Create a new display facade.
    pub fn new(doc: &'a Rope, selection: &'a Selection) -> Self {
        Self { doc, selection }
    }

    /// Get primary cursor position.
    ///
    /// This is the only place where row/col conversion happens.
    pub fn cursor_position(&self) -> Pos {
        let head = self.selection.primary().head;
        self.char_to_pos(head)
    }

    /// Get all cursor positions.
    pub fn all_cursor_positions(&self) -> Vec<Pos> {
        self.selection
            .ranges()
            .iter()
            .map(|range| self.char_to_pos(range.head))
            .collect()
    }

    /// Get primary selection as `SelectionBounds` for UI rendering.
    ///
    /// Returns None if primary selection is a point (no actual selection).
    pub fn selection(&self) -> Option<SelectionBounds> {
        self.bounds_of(self.selection.primary())
    }

    /// Get all non-empty selection bounds.
    pub fn all_selection_bounds(&self) -> Vec<SelectionBounds> {
        self.selection
            .ranges()
            .iter()
            .filter_map(|&range| self.bounds_of(range))
            .collect()
    }

    /// Get document content for display.
    ///
    /// Note: This allocates a String. For large documents, consider
    /// iterating over chunks instead.
    #[inline]
    pub fn content(&self) -> String {
        self.doc.to_string()
    }

    /// Get a specific line by index.
    pub fn line(&self, idx: usize) -> Option<String> {
        if idx < self.doc.len_lines() {
            Some(self.doc.line(idx).to_string())
        } else {
            None
        }
    }

    fn bounds_of(&self, range: Range) -> Option<SelectionBounds> {
        (range.anchor != range.head).then(|| {
            SelectionBounds::from_range(CursorRange::new(
                self.char_to_pos(range.anchor),
                self.char_to_pos(range.head),
            ))
        })
    }

    fn char_to_pos(&self, char_idx: usize) -> Pos {
        let clamped = char_idx.min(self.doc.len_chars());
        let line = self.doc.char_to_line(clamped);
        let line_start = self.doc.line_to_char(line);
        Pos::new(line, clamped - line_start)
    }
}

impl EditorSnapshot {
    /// Create a snapshot from scenario config with a cursor position.
    ///
    /// Converts the position to a char offset using the content.
    /// This is the entry point for loading scenarios into the helix-core representation.
    pub fn from_row_col(content: String, cursor: Pos) -> Self {
        let offset = pos_to_char_offset(&content, cursor);
        Self::single(content, SerializableRange::point(offset))
    }

    /// Create a snapshot from scenario config with a selection.
    ///
    /// Converts the selection ends to char offsets.
    pub fn from_row_col_selection(content: String, sel: CursorRange) -> Self {
        let range = range_to_serializable(&content, sel);
        Self::single(content, range)
    }

    /// Create from scenario config with multiple cursors (point selections).
    pub fn from_multi_cursor(content: String, cursors: &[Pos]) -> Self {
        if cursors.is_empty() {
            return Self::single(content, SerializableRange::point(0));
        }

        let selections: Vec<SerializableRange> = cursors
            .iter()
            .map(|&cursor| SerializableRange::point(pos_to_char_offset(&content, cursor)))
            .collect();

        Self {
            content,
            selections,
            primary_idx: 0,
        }
    }

    /// Create from scenario config with multiple selections.
    pub fn from_multi_selection(content: String, selections: &[CursorRange]) -> Self {
        if selections.is_empty() {
            return Self::single(content, SerializableRange::point(0));
        }

        let ranges: Vec<SerializableRange> = selections
            .iter()
            .map(|&sel| range_to_serializable(&content, sel))
            .collect();

        Self {
            content,
            selections: ranges,
            primary_idx: 0,
        }
    }
}

fn range_to_serializable(content: &str, sel: CursorRange) -> SerializableRange {
    SerializableRange::new(
        pos_to_char_offset(content, sel.anchor()),
        pos_to_char_offset(content, sel.head()),
    )
}

/// Convert a position to a char offset in content.
///
/// This is the central conversion function for row/col -> char offset.
/// Used when loading scenarios from TOML format.
fn pos_to_char_offset(content: &str, pos: Pos) -> usize {
    let mut char_offset = 0;
    for (line_idx, line) in content.lines().enumerate() {
        if line_idx == pos.row() {
            // Clamp column to line length
            let safe_col = pos.col().min(line.chars().count());
            return char_offset + safe_col;
        }
        // Add line length plus newline
        char_offset += line.chars().count() + 1;
    }
    // If row exceeds line count, return end of content
    content.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point_at(content: &str, offset: usize) -> EditorSnapshot {
        EditorSnapshot::new(
            content.to_string(),
            vec![SerializableRange::point(offset)],
            0,
        )
        .unwrap()
    }

    #[test]
    fn new_rejects_states_the_simulator_cannot_hold() {
        let snapshot =
            |selections, primary| EditorSnapshot::new("\u{e9}b".to_string(), selections, primary);
        let point = SerializableRange::point;

        assert_eq!(snapshot(vec![], 0), Err(SnapshotError::NoSelections));
        assert_eq!(
            snapshot(vec![point(0)], 1),
            Err(SnapshotError::PrimaryOutOfRange { primary: 1, len: 1 })
        );
        assert_eq!(
            snapshot(vec![SerializableRange::new(0, 3)], 0),
            Err(SnapshotError::OffsetOutOfBounds { offset: 3, len: 2 })
        );
        assert!(snapshot(vec![SerializableRange::new(2, 0)], 0).is_ok());
    }

    #[test]
    fn selection_bounds_order_their_ends() {
        let (first, last) = (Pos::new(0, 4), Pos::new(1, 0));

        assert_eq!(
            SelectionBounds::new(last, first),
            SelectionBounds::new(first, last)
        );
        assert_eq!(SelectionBounds::new(last, first).start(), first);
    }

    #[test]
    fn test_serializable_range_point() {
        let range = SerializableRange::point(5);
        assert!(range.is_point());
        assert_eq!(range.anchor, 5);
        assert_eq!(range.head, 5);
    }

    #[test]
    fn test_serializable_range_selection() {
        let range = SerializableRange::new(0, 10);
        assert!(!range.is_point());
        assert_eq!(range.anchor, 0);
        assert_eq!(range.head, 10);
    }

    #[test]
    fn test_snapshot_with_cursor() {
        let snap = point_at("hello", 3);
        assert_eq!(snap.content, "hello");
        assert_eq!(snap.block_cursor(), 3);
        assert_eq!(snap.selections.len(), 1);
        assert!(snap.selections[0].is_point());
    }

    #[test]
    fn test_snapshot_matches_content_only() {
        let snap1 = point_at("hello", 0);
        let snap2 = point_at("hello", 3);

        // Different cursor positions but same content
        assert!(snap1.content_matches(&snap2));
    }

    #[test]
    fn test_snapshot_matches_exact() {
        let snap1 = point_at("hello", 3);
        let snap2 = point_at("hello", 3);

        assert!(snap1.matches(&snap2));
    }

    #[test]
    fn test_snapshot_matches_different_cursor() {
        let snap1 = point_at("hello", 0);
        let snap2 = point_at("hello", 3);

        // Single-cursor scenarios: cursor must match
        assert!(!snap1.matches(&snap2));
    }

    #[test]
    fn block_cursor_is_the_grapheme_the_cursor_covers() {
        let snapshot = |anchor, head| {
            EditorSnapshot::new(
                "e\u{301}bc".to_string(),
                vec![SerializableRange::new(anchor, head)],
                0,
            )
            .unwrap()
        };

        assert_eq!(snapshot(2, 2).block_cursor(), 2);
        assert_eq!(snapshot(0, 3).block_cursor(), 2);
        assert_eq!(snapshot(0, 2).block_cursor(), 0);
        assert_eq!(snapshot(3, 0).block_cursor(), 0);
    }

    #[test]
    fn point_target_needs_a_range_of_at_most_one_grapheme() {
        let current = |anchor, head| {
            EditorSnapshot::new(
                "e\u{301}bc".to_string(),
                vec![SerializableRange::new(anchor, head)],
                0,
            )
            .unwrap()
        };
        let target = |offset| current(offset, offset);

        assert!(current(0, 2).matches(&target(0)), "one two-char grapheme");
        assert!(current(2, 0).matches(&target(0)), "backward");
        assert!(current(2, 3).matches(&target(2)));
        assert!(!current(0, 3).matches(&target(2)), "two graphemes");
        assert!(
            !current(2, 3).matches(&target(3)),
            "the head is not the cursor"
        );
    }

    #[test]
    fn points_target_applies_the_point_rule_to_every_range() {
        let snapshot = |ranges: Vec<SerializableRange>| {
            EditorSnapshot::new("abcdef".to_string(), ranges, 0).unwrap()
        };
        let point = SerializableRange::point;
        let new = SerializableRange::new;
        let target = snapshot(vec![point(0), point(3)]);

        assert!(snapshot(vec![new(3, 4), point(0)]).matches(&target));
        assert!(
            !snapshot(vec![new(0, 2), point(3)]).matches(&target),
            "wide range"
        );
        assert!(
            !snapshot(vec![point(0)]).matches(&target),
            "a cursor is missing"
        );
    }

    #[test]
    fn test_snapshot_matches_multi_selection_order_independent() {
        let snap1 = EditorSnapshot::new(
            "hello world".to_string(),
            vec![SerializableRange::new(0, 5), SerializableRange::new(6, 11)],
            0,
        )
        .unwrap();
        let snap2 = EditorSnapshot::new(
            "hello world".to_string(),
            vec![SerializableRange::new(6, 11), SerializableRange::new(0, 5)],
            1,
        )
        .unwrap();

        // Order-independent comparison for multi-selection
        assert!(snap1.matches(&snap2));
    }

    #[test]
    fn test_display_cursor_position() {
        let rope = Rope::from("line 1\nline 2\nline 3");
        let selection = Selection::point(7); // Start of "line 2"

        let display = EditorDisplay::new(&rope, &selection);
        assert_eq!(display.cursor_position(), Pos::new(1, 0));
    }

    #[test]
    fn test_display_cursor_position_middle_of_line() {
        let rope = Rope::from("hello world");
        let selection = Selection::point(6); // On 'w'

        let display = EditorDisplay::new(&rope, &selection);
        assert_eq!(display.cursor_position(), Pos::new(0, 6));
    }

    #[test]
    fn test_display_selection_bounds() {
        let rope = Rope::from("hello world");
        let selection = Selection::single(0, 5); // "hello"

        let display = EditorDisplay::new(&rope, &selection);
        let bounds = display.selection().unwrap();

        assert_eq!(bounds.start(), Pos::new(0, 0));
        assert_eq!(bounds.end(), Pos::new(0, 5));
    }

    #[test]
    fn test_display_backward_selection_is_normalized() {
        let rope = Rope::from("hello\nworld");
        let selection = Selection::single(8, 2); // anchor on line 1, head on line 0

        let display = EditorDisplay::new(&rope, &selection);

        assert_eq!(
            display.selection(),
            Some(SelectionBounds::new(Pos::new(0, 2), Pos::new(1, 2)))
        );
        assert_eq!(display.cursor_position(), Pos::new(0, 2));
    }

    #[test]
    fn test_display_no_selection_for_point() {
        let rope = Rope::from("hello");
        let selection = Selection::point(3);

        let display = EditorDisplay::new(&rope, &selection);
        let bounds = display.selection();

        assert!(bounds.is_none());
    }

    #[test]
    fn test_snapshot_from_helix() {
        let rope = Rope::from("test content");
        let selection = Selection::single(0, 4);

        let snap = EditorSnapshot::from_helix(&rope, &selection);

        assert_eq!(snap.content, "test content");
        assert_eq!(snap.selections.len(), 1);
        assert_eq!(snap.selections[0].anchor, 0);
        assert_eq!(snap.selections[0].head, 4);
    }

    #[test]
    fn test_snapshot_to_helix_selection() {
        let snap = EditorSnapshot::new(
            "test".to_string(),
            vec![SerializableRange::new(0, 2), SerializableRange::new(2, 4)],
            1,
        )
        .unwrap();

        let selection = snap.to_helix_selection();

        assert_eq!(selection.ranges().len(), 2);
        assert_eq!(selection.primary_index(), 1);
    }

    // ==================== pos_to_char_offset tests ====================

    #[test]
    fn test_pos_to_char_offset_first_line() {
        let content = "hello\nworld";
        assert_eq!(pos_to_char_offset(content, Pos::new(0, 0)), 0);
        assert_eq!(pos_to_char_offset(content, Pos::new(0, 3)), 3);
        assert_eq!(pos_to_char_offset(content, Pos::new(0, 5)), 5);
    }

    #[test]
    fn test_pos_to_char_offset_second_line() {
        let content = "hello\nworld";
        // Second line starts at char 6 (5 chars + 1 newline)
        assert_eq!(pos_to_char_offset(content, Pos::new(1, 0)), 6);
        assert_eq!(pos_to_char_offset(content, Pos::new(1, 3)), 9);
    }

    #[test]
    fn test_pos_to_char_offset_clamps_column() {
        let content = "hi\nworld";
        // Line 0 has 2 chars, so col 10 should clamp to 2
        assert_eq!(pos_to_char_offset(content, Pos::new(0, 10)), 2);
    }

    #[test]
    fn test_pos_to_char_offset_beyond_lines() {
        let content = "hello";
        // Row 5 doesn't exist, should return end of content
        assert_eq!(pos_to_char_offset(content, Pos::new(5, 0)), 5);
    }

    // ==================== EditorSnapshot::from_row_col tests ====================

    #[test]
    fn test_snapshot_from_row_col() {
        let snap = EditorSnapshot::from_row_col("line 1\nline 2".to_string(), Pos::new(1, 2));

        assert_eq!(snap.content, "line 1\nline 2");
        // Line 1 starts at char 7, plus col 2 = char 9
        assert_eq!(snap.block_cursor(), 9);
    }

    #[test]
    fn test_snapshot_from_row_col_selection() {
        let snap = EditorSnapshot::from_row_col_selection(
            "hello world".to_string(),
            CursorRange::new(Pos::new(0, 0), Pos::new(0, 5)), // Select "hello"
        );

        assert_eq!(snap.selections.len(), 1);
        assert_eq!(snap.selections[0].anchor, 0);
        assert_eq!(snap.selections[0].head, 5);
    }

    #[test]
    fn test_snapshot_from_multi_cursor() {
        let snap = EditorSnapshot::from_multi_cursor(
            "hello\nworld".to_string(),
            &[Pos::new(0, 0), Pos::new(1, 0)],
        );

        assert_eq!(snap.selections.len(), 2);
        assert_eq!(snap.selections[0].anchor, 0);
        assert_eq!(snap.selections[0].head, 0);
        assert_eq!(snap.selections[1].anchor, 6);
        assert_eq!(snap.selections[1].head, 6);
    }

    #[test]
    fn test_snapshot_from_multi_selection() {
        let snap = EditorSnapshot::from_multi_selection(
            "hello world".to_string(),
            &[
                CursorRange::new(Pos::new(0, 0), Pos::new(0, 5)),
                CursorRange::new(Pos::new(0, 6), Pos::new(0, 11)),
            ],
        );

        assert_eq!(snap.selections.len(), 2);
        assert_eq!(snap.selections[0].anchor, 0);
        assert_eq!(snap.selections[0].head, 5);
        assert_eq!(snap.selections[1].anchor, 6);
        assert_eq!(snap.selections[1].head, 11);
    }

    #[test]
    fn test_scenario_line_selection_conversion() {
        // Reproduce the select_line_001 scenario issue
        // Target: selection = [1, 0, 2, 0] means row 1 col 0 to row 2 col 0
        let content = "fn main() {\n    let x = 1;\n    let y = 2;\n}";

        // Target snapshot from TOML config
        let target_snap = EditorSnapshot::from_row_col_selection(
            content.to_string(),
            CursorRange::new(Pos::new(1, 0), Pos::new(2, 0)),
        );

        // Calculate what the char offsets should be:
        // "fn main() {\n" = 12 chars (11 + 1 newline)
        // Row 1: "    let x = 1;\n" = 15 chars (14 + 1 newline)
        // Row 1 starts at char 12
        // Row 2 starts at char 12 + 15 = 27

        assert_eq!(target_snap.selections.len(), 1);
        assert_eq!(
            target_snap.selections[0].anchor, 12,
            "anchor should be start of row 1"
        );
        assert_eq!(
            target_snap.selections[0].head, 27,
            "head should be start of row 2"
        );
    }

    #[test]
    fn test_scenario_line_selection_matching() {
        // Test that a simulator state matches the target
        let content = "fn main() {\n    let x = 1;\n    let y = 2;\n}";

        // Target: line selection from row 1 to row 2
        let target = EditorSnapshot::from_row_col_selection(
            content.to_string(),
            CursorRange::new(Pos::new(1, 0), Pos::new(2, 0)),
        );

        // Current: same selection (as if we executed 'x' on line 1)
        // Row 1 starts at char 12, Row 2 starts at char 27
        let current =
            EditorSnapshot::new(content.to_string(), vec![SerializableRange::new(12, 27)], 0)
                .unwrap();

        assert!(current.matches(&target), "Same selection should match");
    }

    #[test]
    fn test_helix_select_line_matches_toml_target() {
        use crate::helix::HelixSimulator;
        use crate::helix::registry::normal_registry;
        // Verify that helix-core 'x' command result matches TOML target
        // even when anchor/head are in different order
        let content = "fn main() {\n    let x = 1;\n    let y = 2;\n}";

        let mut sim = HelixSimulator::new(content.to_string());

        // Position at row 1, col 6 (char 18)
        sim.selection = helix_core::Selection::point(18);

        // Execute select line command
        normal_registry().execute(&mut sim, "x").unwrap();

        let current_snap = sim.to_snapshot();

        // Target from TOML: selection = [1, 0, 2, 0]
        let target_snap = EditorSnapshot::from_row_col_selection(
            content.to_string(),
            CursorRange::new(Pos::new(1, 0), Pos::new(2, 0)),
        );

        // Helix produces (anchor=27, head=12), TOML produces (anchor=12, head=27)
        // These should match because they represent the same range
        assert!(current_snap.matches(&target_snap));
    }
}
