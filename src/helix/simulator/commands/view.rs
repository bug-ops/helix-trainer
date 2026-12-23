//! View commands (z, zt, zb, zm, zj, zk) and the paging keys (Ctrl-b, Ctrl-f,
//! Ctrl-u, Ctrl-d), which share one scroll of the view
//!
//! The view is sized by whoever draws it and follows the cursor after every key.

use super::movement::{move_vertically_all, vertical_movement};
use super::selection::visual_position;
use crate::helix::error::SimulatorError;
use crate::helix::indent::TabWidth;
use crate::helix::simulator::snapshot::EditorSnapshot;
use crate::helix::simulator::view_state::{CursorCell, ViewAlignment, ViewSize, ViewState};
use crate::helix::simulator::{AnyModeSimulator, EditorMode, HelixSimulator};
use crate::helix::{EditorDisplay, Pos};
use helix_core::graphemes::{grapheme_width, next_grapheme_boundary};
use helix_core::movement::Direction;
use helix_core::{Range, Rope, Selection};
use std::borrow::Cow;

/// Whether a scroll takes the cursor along (`hx` `sync_cursor`)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CursorSync {
    /// Every range moves as many lines as the view
    Follow,
    /// The cursor stays unless the view scrolled past it
    Keep,
}

/// Scroll the view `offset` lines in `direction`, as `hx` `scroll`
///
/// With [`CursorSync::Follow`] every range moves by the same number of lines,
/// extending in Select mode. With [`CursorSync::Keep`] the cursor stays unless
/// the view left it behind the scrolloff band: then the primary range becomes
/// a point at the start of the band's edge line (in Select mode only its head
/// moves).
fn scroll<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    offset: usize,
    direction: Direction,
    sync: CursorSync,
) {
    let total_lines = sim.doc.len_lines();
    match direction {
        Direction::Forward => sim.view_state.scroll_down(offset, total_lines),
        Direction::Backward => sim.view_state.scroll_up(offset),
    }

    if sync == CursorSync::Follow {
        let movement = vertical_movement(sim);
        move_vertically_all(sim, direction, offset, movement);
        return;
    }

    let text = sim.doc.slice(..);
    let primary = sim.selection.primary();
    let band_line = match direction {
        Direction::Forward => sim.view_state.top_band_line(),
        Direction::Backward => sim.view_state.bottom_band_line(),
    };
    let head = text.line_to_char(band_line.min(total_lines));
    let cursor = primary.cursor(text);
    let cursor_in_band = match direction {
        Direction::Forward => head <= cursor,
        Direction::Backward => head >= cursor,
    };
    if cursor_in_band {
        return;
    }
    let anchor = if sim.select_mode {
        primary.anchor
    } else {
        head
    };
    let primary_index = sim.selection.primary_index();
    sim.selection = sim
        .selection
        .clone()
        .replace(primary_index, Range::new(anchor, head));
}

/// Line of the primary cursor: `hx` `cursor()`, which for a forward selection is
/// the last selected character, not the exclusive `head`
fn primary_cursor_line<M: EditorMode>(sim: &HelixSimulator<M>) -> usize {
    let cursor = sim.selection.primary().cursor(sim.doc.slice(..));
    sim.doc.char_to_line(cursor)
}

/// The display cell of the primary cursor of `selection` in `doc`
fn cell_of(doc: &Rope, selection: &Selection, tab_width: TabWidth) -> CursorCell {
    let text = doc.slice(..);
    let cursor = selection.primary().cursor(text);
    let (row, col) = visual_position(text, cursor, tab_width);
    let under = Cow::from(text.slice(cursor..next_grapheme_boundary(text, cursor)));
    // Past the end of the document there is no grapheme to measure.
    let width = if under.is_empty() {
        1
    } else {
        grapheme_width(&under)
    };
    CursorCell {
        row,
        col,
        last_col: col + width.saturating_sub(1),
    }
}

fn primary_cursor_cell<M: EditorMode>(sim: &HelixSimulator<M>) -> CursorCell {
    cell_of(&sim.doc, &sim.selection, sim.language.tab_width)
}

/// Where `hx` draws the cursors of `selection`: on the grapheme under each one,
/// which for a forward selection is its last and not its `head`; primary first
fn drawn_cursors(doc: &Rope, selection: &Selection) -> Vec<Pos> {
    let text = doc.slice(..);
    let points = selection
        .clone()
        .transform(|range| Range::point(range.cursor(text)));
    let mut cursors = EditorDisplay::new(doc, &points).all_cursor_positions();
    cursors.swap(0, points.primary_index());
    cursors
}

/// [`drawn_cursors`] of the selection a snapshot describes
pub(crate) fn snapshot_drawn_cursors(snapshot: &EditorSnapshot) -> Vec<Pos> {
    drawn_cursors(
        &Rope::from(snapshot.content()),
        &snapshot.to_helix_selection(),
    )
}

/// The display cell of the primary cursor a snapshot describes
pub(crate) fn snapshot_cursor_cell(snapshot: &EditorSnapshot, tab_width: TabWidth) -> CursorCell {
    let doc = Rope::from(snapshot.content());
    cell_of(&doc, &snapshot.to_helix_selection(), tab_width)
}

/// Move the view, never the cursor, until the cursor is inside the `scrolloff`
/// margins: what `hx` does after every key
pub(in crate::helix::simulator) fn ensure_cursor_in_view<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) {
    let cell = primary_cursor_cell(sim);
    sim.view_state.follow(cell);
}

fn fit<M: EditorMode>(sim: &mut HelixSimulator<M>, size: ViewSize) {
    sim.view_state.resize(size);
    ensure_cursor_in_view(sim);
}

impl AnyModeSimulator {
    /// Resize the view and keep the cursor in it; text and selection stay as they are
    pub(crate) fn fit_view(&mut self, size: ViewSize) {
        match self {
            Self::Normal(sim) => fit(sim, size),
            Self::Insert(sim) => fit(sim, size),
        }
    }

    /// Fit the view as for a file just opened: from the first line and column
    pub(crate) fn open_view(&mut self, size: ViewSize) {
        match self {
            Self::Normal(sim) => sim.view_state.rewind(),
            Self::Insert(sim) => sim.view_state.rewind(),
        }
        self.fit_view(size);
    }

    /// The view and the cell its cursor is in
    pub(crate) fn view_and_cursor(&self) -> (&ViewState, CursorCell) {
        match self {
            Self::Normal(sim) => (&sim.view_state, primary_cursor_cell(sim)),
            Self::Insert(sim) => (&sim.view_state, primary_cursor_cell(sim)),
        }
    }

    /// The positions the cursors are drawn on, primary first
    pub(crate) fn drawn_cursors(&self) -> Vec<Pos> {
        match self {
            Self::Normal(sim) => drawn_cursors(&sim.doc, &sim.selection),
            Self::Insert(sim) => drawn_cursors(&sim.doc, &sim.selection),
        }
    }

    /// Whether the view is what the command of `alignment` would leave here
    pub(crate) fn view_is_aligned(&self, alignment: ViewAlignment) -> bool {
        let (view, cursor) = self.view_and_cursor();
        view.aligned(alignment, cursor) == *view
    }
}

/// Center the view on the cursor when a search put it outside the view
pub(super) fn center_if_outside_view<M: EditorMode>(sim: &mut HelixSimulator<M>) {
    let line = primary_cursor_line(sim);
    sim.view_state.center_if_outside(line);
}

/// Page up (Ctrl-b command): scroll one view height, the cursor stays unless
/// the view passed it
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn page_up<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    let height = sim.view_state.visible_lines();
    scroll(sim, height, Direction::Backward, CursorSync::Keep);
    Ok(())
}

/// Page down (Ctrl-f command): scroll one view height, the cursor stays unless
/// the view passed it
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn page_down<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    let height = sim.view_state.visible_lines();
    scroll(sim, height, Direction::Forward, CursorSync::Keep);
    Ok(())
}

/// Half page up (Ctrl-u command): scroll half a view height and move every
/// range with it
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn half_page_up<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    let half = sim.view_state.visible_lines() / 2;
    scroll(sim, half, Direction::Backward, CursorSync::Follow);
    Ok(())
}

/// Half page down (Ctrl-d command): scroll half a view height and move every
/// range with it
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn half_page_down<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    let half = sim.view_state.visible_lines() / 2;
    scroll(sim, half, Direction::Forward, CursorSync::Follow);
    Ok(())
}

/// Center viewport on cursor line (z or zz command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn view_center<M: crate::helix::simulator::EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    let cursor_line = primary_cursor_line(sim);

    sim.view_state.center_on_line(cursor_line);
    Ok(())
}

/// Align cursor line to top of viewport (zt command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn view_align_top<M: crate::helix::simulator::EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    let cursor_line = primary_cursor_line(sim);

    sim.view_state.align_top(cursor_line);
    Ok(())
}

/// Align cursor line to bottom of viewport (zb command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn view_align_bottom<M: crate::helix::simulator::EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    let cursor_line = primary_cursor_line(sim);

    sim.view_state.align_bottom(cursor_line);
    Ok(())
}

/// Center viewport horizontally on cursor column (zm command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn view_center_horizontal<M: crate::helix::simulator::EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    let cursor_col = primary_cursor_cell(sim).col;

    sim.view_state.center_on_col(cursor_col);
    Ok(())
}

/// Scroll viewport down by one line (zj command); the cursor stays in the
/// scrolloff band
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn scroll_down<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    scroll(sim, 1, Direction::Forward, CursorSync::Keep);
    Ok(())
}

/// Scroll viewport up by one line (zk command); the cursor stays in the
/// scrolloff band
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn scroll_up<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    scroll(sim, 1, Direction::Backward, CursorSync::Keep);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helix::simulator::NormalMode;
    use helix_core::Selection;

    fn create_multiline_sim(lines: usize) -> HelixSimulator<NormalMode> {
        let content = (0..lines)
            .map(|i| format!("line {i}\n"))
            .collect::<Vec<_>>()
            .concat();
        HelixSimulator::new(content)
    }

    #[test]
    fn test_view_center() {
        let mut sim = create_multiline_sim(100);

        // Move cursor to line 50
        let line_start = sim.doc.line_to_char(50);
        sim.selection = Selection::point(line_start);

        // Set viewport size for predictable results
        sim.view_state.set_size(20, 80);

        view_center(&mut sim).unwrap();

        // hx align_view(Center): relative = (20 - 1) / 2 = 9
        assert_eq!(sim.view_state.top_line(), 41);
    }

    #[test]
    fn test_view_commands_use_the_cursor_not_the_exclusive_head() {
        let mut sim = create_multiline_sim(100);
        sim.view_state.set_size(20, 80);
        let (from, to) = (sim.doc.line_to_char(50), sim.doc.line_to_char(51));
        sim.selection = Selection::single(from, to);

        view_align_top(&mut sim).unwrap();

        assert_eq!(sim.view_state.top_line(), 50);
    }

    #[test]
    fn test_view_center_does_not_clamp_at_document_end() {
        let mut sim = create_multiline_sim(100);
        sim.selection = Selection::point(sim.doc.line_to_char(98));
        sim.view_state.set_size(20, 80);

        view_center(&mut sim).unwrap();

        assert_eq!(sim.view_state.top_line(), 89);
    }

    #[test]
    fn test_view_align_top() {
        let mut sim = create_multiline_sim(100);

        // Move cursor to line 30
        let line_start = sim.doc.line_to_char(30);
        sim.selection = Selection::point(line_start);

        view_align_top(&mut sim).unwrap();

        // Cursor line should be at top
        assert_eq!(sim.view_state.top_line(), 30);
    }

    #[test]
    fn test_view_align_bottom() {
        let mut sim = create_multiline_sim(100);

        // Move cursor to line 30
        let line_start = sim.doc.line_to_char(30);
        sim.selection = Selection::point(line_start);

        // Set viewport size
        sim.view_state.set_size(20, 80);

        view_align_bottom(&mut sim).unwrap();

        // Cursor line should be at bottom (30 - 19 = 11)
        assert_eq!(sim.view_state.top_line(), 11);
    }

    #[test]
    fn test_scroll_down() {
        let mut sim = create_multiline_sim(100);
        sim.view_state.set_size(20, 80);

        assert_eq!(sim.view_state.top_line(), 0);

        scroll_down(&mut sim).unwrap();
        assert_eq!(sim.view_state.top_line(), 1);

        scroll_down(&mut sim).unwrap();
        assert_eq!(sim.view_state.top_line(), 2);
    }

    #[test]
    fn test_scroll_up() {
        let mut sim = create_multiline_sim(100);
        sim.view_state.set_size(20, 80);

        // Start at line 10
        sim.view_state.scroll_down(10, 100);
        assert_eq!(sim.view_state.top_line(), 10);

        scroll_up(&mut sim).unwrap();
        assert_eq!(sim.view_state.top_line(), 9);

        scroll_up(&mut sim).unwrap();
        assert_eq!(sim.view_state.top_line(), 8);
    }

    #[test]
    fn test_scroll_down_at_end() {
        let mut sim = create_multiline_sim(50);
        sim.view_state.set_size(20, 80);

        // Try to scroll past end
        for _ in 0..100 {
            scroll_down(&mut sim).unwrap();
        }

        // The last line may reach the top of the view, as in hx
        // Note: create_multiline_sim creates lines with trailing \n, so rope may see 51 lines
        let last_line = sim.doc.len_lines() - 1;
        assert_eq!(sim.view_state.top_line(), last_line);
    }

    #[test]
    fn test_scroll_up_at_start() {
        let mut sim = create_multiline_sim(50);
        sim.view_state.set_size(20, 80);

        // Try to scroll past start
        for _ in 0..10 {
            scroll_up(&mut sim).unwrap();
        }

        // Should stay at 0
        assert_eq!(sim.view_state.top_line(), 0);
    }

    #[test]
    fn test_view_center_horizontal() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new(
            "short\nvery long line with lots of content here\nshort".to_string(),
        );

        // Move cursor to column 30 of long line
        let line_start = sim.doc.line_to_char(1);
        sim.selection = Selection::point(line_start + 30);

        sim.view_state.set_size(20, 40);

        view_center_horizontal(&mut sim).unwrap();

        // Column 30 should be centered (30 - 20 = 10)
        assert_eq!(sim.view_state.left_col(), 10);
    }
}
