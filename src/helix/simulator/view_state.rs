//! View state management for Helix simulator
//!
//! Provides viewport tracking for view commands (z, zt, zb, zm, zj, zk).
//! The view state tracks the visible portion of the document: its lines and,
//! measured in display cells, its columns.

use serde::Deserialize;
use std::num::NonZeroU16;

/// Lines and columns `hx` keeps between the cursor and the view edge (`scrolloff`)
const SCROLLOFF: usize = 5;

/// Height and width of a view in cells
///
/// The size follows the editor panel on screen; a scenario may pin either axis.
///
/// # Examples
///
/// ```
/// use helix_trainer::helix::simulator::view_state::ViewSize;
///
/// assert_eq!((ViewSize::DEFAULT.rows.get(), ViewSize::DEFAULT.cols.get()), (24, 80));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewSize {
    /// Lines of the view
    pub rows: NonZeroU16,
    /// Display cells of the view
    pub cols: NonZeroU16,
}

impl ViewSize {
    /// The size of a view nothing is drawn from
    pub const DEFAULT: Self = Self {
        rows: NonZeroU16::new(24).unwrap(),
        cols: NonZeroU16::new(80).unwrap(),
    };
}

/// Where a view command puts the cursor, as a scenario names it in `view.target`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewAlignment {
    /// `zt`: the cursor line at the top
    Top,
    /// `zz`: the cursor line in the middle
    Center,
    /// `zb`: the cursor line at the bottom
    Bottom,
    /// `zm`: the cursor column in the middle
    Middle,
}

/// The cell of the document a cursor is drawn in
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CursorCell {
    /// Document line
    pub(crate) row: usize,
    /// Display column: tabs advance to their stop, wide characters take two
    pub(crate) col: usize,
    /// Last display column the cursor needs: `col + 1` on a wide character, else `col`
    pub(crate) last_col: usize,
}

/// View state for the editor viewport
///
/// Tracks the visible portion of the document for scrolling
/// and viewport alignment operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewState {
    /// First visible line (0-indexed)
    top_line: usize,
    /// First visible display column (0-indexed, for horizontal scrolling)
    left_col: usize,
    /// Height and width of the viewport
    size: ViewSize,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            top_line: 0,
            left_col: 0,
            size: ViewSize::DEFAULT,
        }
    }
}

impl ViewState {
    /// Create a new view state with default viewport size
    pub fn new() -> Self {
        Self::default()
    }

    /// Get the first visible line
    pub fn top_line(&self) -> usize {
        self.top_line
    }

    /// Get the number of visible lines
    pub fn visible_lines(&self) -> usize {
        usize::from(self.size.rows.get())
    }

    /// Get the first visible display column
    pub fn left_col(&self) -> usize {
        self.left_col
    }

    /// Get the number of visible display columns
    pub fn visible_cols(&self) -> usize {
        usize::from(self.size.cols.get())
    }

    /// Get the last visible line (exclusive)
    ///
    /// Uses `saturating_add` to prevent overflow on extreme values.
    pub fn bottom_line(&self) -> usize {
        self.top_line.saturating_add(self.visible_lines())
    }

    /// Change the viewport size, keeping its origin
    pub(crate) fn resize(&mut self, size: ViewSize) {
        self.size = size;
    }

    /// Put the origin back at the first line and column, as for a file just opened
    pub(crate) fn rewind(&mut self) {
        self.top_line = 0;
        self.left_col = 0;
    }

    /// Set the viewport size from plain numbers
    #[cfg(test)]
    pub(crate) fn set_size(&mut self, rows: u16, cols: u16) {
        self.resize(ViewSize {
            rows: NonZeroU16::new(rows).expect("a view has lines"),
            cols: NonZeroU16::new(cols).expect("a view has columns"),
        });
    }

    /// Center the viewport vertically on a given line (`hx` `align_view(Center)`)
    ///
    /// The cursor lands on row `(H - 1) / 2`; the view is not clamped at the
    /// document end, so a cursor near the last line leaves blank rows below.
    pub fn center_on_line(&mut self, cursor_line: usize) {
        self.top_line = cursor_line.saturating_sub(self.visible_lines().saturating_sub(1) / 2);
    }

    /// Align the viewport so cursor line is at the top
    pub fn align_top(&mut self, cursor_line: usize) {
        self.top_line = cursor_line;
    }

    /// Align the viewport so cursor line is at the bottom
    pub fn align_bottom(&mut self, cursor_line: usize) {
        self.top_line = cursor_line.saturating_sub(self.visible_lines().saturating_sub(1));
    }

    /// Center the viewport horizontally on a given display column
    pub fn center_on_col(&mut self, cursor_col: usize) {
        self.left_col = cursor_col.saturating_sub(self.visible_cols() / 2);
    }

    /// Scroll down by count lines, as far as the last line of the document
    /// (`hx` lets the last line reach the top of the view)
    pub fn scroll_down(&mut self, count: usize, total_lines: usize) {
        let last_line = total_lines.saturating_sub(1);
        self.top_line = self.top_line.saturating_add(count).min(last_line);
    }

    /// Scroll up by count lines
    pub fn scroll_up(&mut self, count: usize) {
        self.top_line = self.top_line.saturating_sub(count);
    }

    /// Lines kept above the cursor: `hx` leaves a gap in the middle of a
    /// view that is too small for the full `scrolloff`
    pub fn top_margin(&self) -> usize {
        SCROLLOFF.min(self.visible_lines().saturating_sub(1) / 2)
    }

    /// Lines kept below the cursor
    pub fn bottom_margin(&self) -> usize {
        SCROLLOFF.min(self.visible_lines() / 2)
    }

    /// The line a forward page scroll puts the cursor on when it is above it
    pub fn top_band_line(&self) -> usize {
        self.top_line.saturating_add(self.top_margin())
    }

    /// The line a backward page scroll puts the cursor on when it is below it
    pub fn bottom_band_line(&self) -> usize {
        self.top_line
            .saturating_add(self.visible_lines().saturating_sub(self.top_margin() + 1))
    }

    /// Move the view, never the cursor, until `cursor_line` is inside the
    /// `scrolloff` margins (`hx` `ensure_cursor_in_view`)
    pub fn ensure_cursor_in_view(&mut self, cursor_line: usize) {
        let (top_margin, bottom_margin) = (self.top_margin(), self.bottom_margin());
        if cursor_line < self.top_line.saturating_add(top_margin) {
            self.top_line = cursor_line.saturating_sub(top_margin);
        } else if cursor_line.saturating_add(bottom_margin) >= self.bottom_line() {
            let below = self.visible_lines().saturating_sub(bottom_margin + 1);
            self.top_line = cursor_line.saturating_sub(below);
        }
    }

    /// Move the view until `cursor_col` is inside the horizontal `scrolloff`
    /// margins (the horizontal half of `hx` `ensure_cursor_in_view`)
    pub(crate) fn ensure_column_in_view(&mut self, cursor_col: usize) {
        let left_margin = SCROLLOFF.min(self.visible_cols().saturating_sub(1) / 2);
        let right_margin = SCROLLOFF.min(self.visible_cols() / 2);
        let last_col = self.left_col.saturating_add(self.visible_cols() - 1);
        let rightmost = last_col.saturating_sub(right_margin);
        if cursor_col > rightmost {
            self.left_col += cursor_col - rightmost;
        } else if cursor_col < self.left_col.saturating_add(left_margin) {
            self.left_col = cursor_col.saturating_sub(left_margin);
        }
    }

    /// Whether `cell` is one of the cells of the view, margins aside
    pub(crate) fn contains(&self, cell: CursorCell) -> bool {
        (self.top_line..self.bottom_line()).contains(&cell.row)
            && cell.col >= self.left_col
            && cell.last_col < self.left_col.saturating_add(self.visible_cols())
    }

    /// Move the view, never the cursor, until both axes hold `cell`
    pub(crate) fn follow(&mut self, cell: CursorCell) {
        self.ensure_cursor_in_view(cell.row);
        self.ensure_column_in_view(cell.col);
    }

    /// This view after the command of `alignment` ran with the cursor at `cell`
    pub(crate) fn aligned(&self, alignment: ViewAlignment, cell: CursorCell) -> Self {
        let mut view = self.clone();
        match alignment {
            ViewAlignment::Top => view.align_top(cell.row),
            ViewAlignment::Center => view.center_on_line(cell.row),
            ViewAlignment::Bottom => view.align_bottom(cell.row),
            ViewAlignment::Middle => view.center_on_col(cell.col),
        }
        view.follow(cell);
        view
    }

    /// Center the view on `cursor_line` unless it is already inside the view,
    /// margins aside (`hx` `ensure_cursor_in_view_center`, used after a search)
    pub fn center_if_outside(&mut self, cursor_line: usize) {
        if cursor_line < self.top_line || cursor_line >= self.bottom_line() {
            self.top_line = cursor_line.saturating_sub(self.visible_lines().saturating_sub(1) / 2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sized(rows: u16, cols: u16) -> ViewState {
        let mut state = ViewState::default();
        state.set_size(rows, cols);
        state
    }

    #[test]
    fn test_view_state_new() {
        let state = ViewState::new();
        assert_eq!(state.top_line(), 0);
        assert_eq!(state.left_col(), 0);
        assert_eq!(state.visible_lines(), 24);
        assert_eq!(state.visible_cols(), 80);
    }

    #[test]
    fn test_center_on_line() {
        let mut state = sized(10, 80);

        state.center_on_line(50);
        assert_eq!(state.top_line(), 46);

        state.center_on_line(3);
        assert_eq!(state.top_line(), 0);

        // No clamp at the document end
        state.center_on_line(98);
        assert_eq!(state.top_line(), 94);
    }

    #[test]
    fn test_align_top() {
        let mut state = sized(10, 80);
        state.align_top(25);
        assert_eq!(state.top_line(), 25);
    }

    #[test]
    fn test_align_bottom() {
        let mut state = sized(10, 80);
        state.align_bottom(25);
        assert_eq!(state.top_line(), 16);
    }

    #[test]
    fn test_center_on_col() {
        let mut state = sized(10, 80);

        // Column in middle
        state.center_on_col(100);
        assert_eq!(state.left_col(), 60);

        // Column near start
        state.center_on_col(10);
        assert_eq!(state.left_col(), 0);
    }

    #[test]
    fn ensure_column_in_view_keeps_the_scrolloff_on_both_sides() {
        let mut state = sized(24, 40);
        state.ensure_column_in_view(34);
        assert_eq!(state.left_col(), 0);
        state.ensure_column_in_view(35);
        assert_eq!(state.left_col(), 1);
        state.ensure_column_in_view(100);
        assert_eq!(state.left_col(), 66);
        state.ensure_column_in_view(71);
        assert_eq!(state.left_col(), 66);
        state.ensure_column_in_view(70);
        assert_eq!(state.left_col(), 65);
        state.ensure_column_in_view(0);
        assert_eq!(state.left_col(), 0);
    }

    #[test]
    fn a_narrow_view_leaves_a_gap_between_the_horizontal_margins() {
        let mut state = sized(24, 6);
        state.ensure_column_in_view(10);
        assert_eq!(state.left_col(), 8);
        state.ensure_column_in_view(9);
        assert_eq!(state.left_col(), 7);
    }

    #[test]
    fn aligned_runs_the_command_and_then_keeps_the_cursor_in_view() {
        let cell = CursorCell {
            row: 29,
            col: 0,
            last_col: 0,
        };
        let view = ViewState::new();
        let top = |alignment| view.aligned(alignment, cell).top_line();

        assert_eq!(top(ViewAlignment::Top), 24);
        assert_eq!(top(ViewAlignment::Center), 18);
        assert_eq!(top(ViewAlignment::Bottom), 11);
    }

    #[test]
    fn test_scroll_down() {
        let mut state = sized(10, 80);

        state.scroll_down(5, 100);
        assert_eq!(state.top_line(), 5);

        // The last line may reach the top of the view
        state.scroll_down(100, 100);
        assert_eq!(state.top_line(), 99);
    }

    #[test]
    fn test_scroll_up() {
        let mut state = sized(10, 80);
        state.top_line = 20;

        state.scroll_up(5);
        assert_eq!(state.top_line(), 15);

        // Don't scroll past start
        state.scroll_up(100);
        assert_eq!(state.top_line(), 0);
    }

    #[test]
    fn margins_leave_a_gap_in_a_small_view() {
        assert_eq!(sized(24, 80).top_margin(), 5);
        assert_eq!(sized(24, 80).bottom_margin(), 5);
        assert_eq!(
            (sized(6, 80).top_margin(), sized(6, 80).bottom_margin()),
            (2, 3)
        );
        assert_eq!(
            (sized(1, 80).top_margin(), sized(1, 80).bottom_margin()),
            (0, 0)
        );
    }

    #[test]
    fn band_lines_follow_the_margins() {
        let mut state = sized(24, 80);
        state.top_line = 10;
        assert_eq!(state.top_band_line(), 15);
        assert_eq!(state.bottom_band_line(), 28);
    }

    #[test]
    fn ensure_cursor_in_view_moves_the_view_just_enough() {
        let mut state = sized(24, 80);
        state.ensure_cursor_in_view(10);
        assert_eq!(state.top_line(), 0);
        state.ensure_cursor_in_view(29);
        assert_eq!(state.top_line(), 11);
        state.ensure_cursor_in_view(12);
        assert_eq!(state.top_line(), 7);
        state.ensure_cursor_in_view(0);
        assert_eq!(state.top_line(), 0);
    }

    #[test]
    fn center_if_outside_leaves_a_visible_cursor_alone() {
        let mut state = sized(24, 80);
        state.top_line = 10;
        state.center_if_outside(12);
        assert_eq!(state.top_line(), 10);
        state.center_if_outside(50);
        assert_eq!(state.top_line(), 39);
        state.center_if_outside(3);
        assert_eq!(state.top_line(), 0);
    }

    #[test]
    fn test_bottom_line() {
        let mut state = sized(10, 80);
        state.top_line = 20;
        assert_eq!(state.bottom_line(), 30);
    }

    #[test]
    fn test_set_size() {
        let mut state = ViewState::new();
        state.set_size(50, 100);
        assert_eq!(state.visible_lines(), 50);
        assert_eq!(state.visible_cols(), 100);
    }

    #[test]
    fn test_saturating_add_no_overflow() {
        let mut state = ViewState::new();
        state.top_line = usize::MAX - 10;

        // Should not overflow
        let bottom = state.bottom_line();
        assert_eq!(bottom, usize::MAX);
    }
}
