//! Editor text rendering with cursor and selection

use super::helpers::find_surrounding_brackets;
use crate::game::PlayableScenario;
use crate::helix::indent::TabWidth;
use crate::helix::simulator::view_state::{CursorCell, ViewState};
use crate::helix::{Pos, SelectionBounds};
use crate::ui::layout::{drawn_cells, editor_panels};
use helix_core::graphemes::grapheme_width;
use helix_core::unicode::segmentation::UnicodeSegmentation;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};
use std::ops::Range;

/// The grapheme clusters of `line`, each with the char columns it covers.
///
/// A styled span has to hold a whole cluster: ratatui draws nothing for a combining mark that
/// is a span of its own. Control characters stay their own clusters, so the columns after a tab
/// keep matching the document's.
pub(super) fn clusters(line: &str) -> impl Iterator<Item = (Range<usize>, &str)> {
    line.graphemes(true).scan(0, |col, cluster| {
        let start = *col;
        *col += cluster.chars().count();
        Some((start..*col, cluster))
    })
}

/// Type of preview highlight
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PreviewType {
    /// Surround replace - yellow highlight for brackets to be replaced
    Replace,
    /// Surround delete - red highlight for brackets to be deleted
    Delete,
}

/// Cursor information for multi-cursor rendering.
///
/// Encapsulates cursor position and primary/secondary status for style differentiation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CursorInfo {
    /// Document position of the cursor
    pub pos: Pos,
    /// Whether this is the primary cursor
    pub is_primary: bool,
}

/// The cursors at `positions`, of which the first is the primary one.
fn cursor_infos(positions: &[Pos]) -> Vec<CursorInfo> {
    positions
        .iter()
        .enumerate()
        .map(|(idx, &pos)| CursorInfo {
            pos,
            is_primary: idx == 0,
        })
        .collect()
}

impl CursorInfo {
    /// Get cursor style based on primary/secondary status.
    ///
    /// Primary cursor: white background, black foreground
    /// Secondary cursor: cyan background, black foreground
    pub(crate) fn style(&self) -> Style {
        if self.is_primary {
            Style::default()
                .bg(Color::White)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .bg(Color::Cyan)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD)
        }
    }
}

/// Preview highlight for surround operations
///
/// Contains positions of brackets that will be modified and the operation type
#[derive(Debug, Clone, Copy)]
pub(crate) struct PreviewHighlight {
    pub open: Pos,
    pub close: Pos,
    pub preview_type: PreviewType,
}

impl PreviewHighlight {
    /// Create preview highlight by finding surrounding brackets
    pub(crate) fn from_surround_char(
        content: &str,
        cursor: Pos,
        bracket_char: char,
        preview_type: PreviewType,
    ) -> Option<Self> {
        let (open, close) = find_surrounding_brackets(content, cursor, bracket_char)?;
        Some(Self {
            open,
            close,
            preview_type,
        })
    }

    /// Get the highlight color for this preview type
    pub(crate) fn color(&self) -> Color {
        match self.preview_type {
            PreviewType::Replace => Color::Yellow,
            PreviewType::Delete => Color::Red,
        }
    }
}

/// Render a line with multiple cursors.
///
/// Handles multiple cursor positions on a single line, with different styles
/// for primary (white bg) and secondary (cyan bg) cursors.
fn render_line_with_multi_cursor(
    line_text: &str,
    line_color: Color,
    cursors: &[CursorInfo],
    preview_positions: &[usize],
    preview_color: Color,
) -> Line<'static> {
    let mut spans = Vec::new();

    for (cols, cluster) in clusters(line_text) {
        // A cursor on any char of the cluster styles all of it
        let cursor_at_pos = cursors.iter().find(|c| cols.contains(&c.pos.col()));

        let style = cursor_at_pos.map_or_else(
            || {
                if preview_positions.iter().any(|col| cols.contains(col)) {
                    Style::default()
                        .bg(preview_color)
                        .fg(Color::Black)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(line_color)
                }
            },
            CursorInfo::style,
        );

        spans.push(Span::styled(cluster.to_string(), style));
    }

    push_line_end_cursors(&mut spans, line_text, cursors);

    Line::from(spans)
}

/// Append a block for every cursor past the last character of `line_text`.
fn push_line_end_cursors(spans: &mut Vec<Span<'static>>, line_text: &str, cursors: &[CursorInfo]) {
    let line_len = line_text.chars().count();
    for cursor in cursors.iter().filter(|c| c.pos.col() >= line_len) {
        spans.push(Span::styled("\u{2588}".to_string(), cursor.style()));
    }
}

/// Render a line with multiple selections and the cursors drawn over them.
///
/// Handles overlapping selections by using a `HashSet` to track highlighted columns.
fn render_line_with_multi_selection(
    line_text: &str,
    line_idx: usize,
    line_color: Color,
    selections: &[SelectionBounds],
    cursors: &[CursorInfo],
) -> Line<'static> {
    // Build a set of highlighted columns from all selections
    let mut highlighted_cols: std::collections::HashSet<usize> = std::collections::HashSet::new();

    for sel in selections {
        if !line_has_selection(line_idx, sel) {
            continue;
        }

        let start_col = if line_idx == sel.start().row() {
            sel.start().col()
        } else {
            0
        };
        let end_col = if line_idx == sel.end().row() {
            sel.end().col()
        } else {
            line_text.chars().count()
        };

        for col in start_col..end_col {
            highlighted_cols.insert(col);
        }
    }

    let mut spans: Vec<Span<'static>> = clusters(line_text)
        .map(|(mut cols, cluster)| {
            let style = if let Some(cursor) = cursors.iter().find(|c| cols.contains(&c.pos.col())) {
                cursor.style()
            } else if cols.any(|col| highlighted_cols.contains(&col)) {
                Style::default()
                    .bg(super::SELECTION_BG_COLOR)
                    .fg(Color::White)
            } else {
                Style::default().fg(line_color)
            };
            Span::styled(cluster.to_string(), style)
        })
        .collect();
    push_line_end_cursors(&mut spans, line_text, cursors);

    Line::from(spans)
}

/// Get preview highlight positions for a specific line
fn get_preview_positions(preview: Option<PreviewHighlight>, line_idx: usize) -> Vec<usize> {
    let Some(p) = preview else {
        return Vec::new();
    };

    let mut positions = Vec::new();
    if line_idx == p.open.row() {
        positions.push(p.open.col());
    }
    if line_idx == p.close.row() {
        positions.push(p.close.col());
    }
    positions.sort_unstable();
    positions
}

/// Check if a line has selection (accounting for edge cases)
fn line_has_selection(line_idx: usize, sel: &SelectionBounds) -> bool {
    if line_idx == sel.end().row() && sel.end().col() == 0 {
        return false;
    }
    line_idx >= sel.start().row() && line_idx <= sel.end().row()
}

/// The lines a panel draws: those of `content`, followed by the empty line that
/// `str::lines` leaves out (an empty document, or after a final line break) when
/// a cursor is on it.
pub(super) fn panel_lines<'a>(
    content: &'a str,
    cursors: &[CursorInfo],
) -> impl Iterator<Item = &'a str> {
    let empty_last_line = (content.is_empty() || content.ends_with('\n')) && {
        let count = content.lines().count();
        cursors.iter().any(|c| c.pos.row() >= count)
    };
    content.lines().chain(empty_last_line.then_some(""))
}

/// `line` as a panel draws it from display column `skip` on: a tab is spaces up
/// to its stop, and a wide character cut by the edge leaves blank cells.
///
/// Columns are counted as the simulator's view counts them.
fn visible_cells(line: Line<'static>, tab_width: TabWidth, skip: usize) -> Line<'static> {
    let mut col = 0;
    let spans: Vec<Span<'static>> = line
        .spans
        .into_iter()
        .map(|span| {
            let mut text = String::new();
            for grapheme in span.content.graphemes(true) {
                let is_tab = grapheme == "\t";
                let end = if is_tab {
                    tab_width.next_stop(col)
                } else {
                    col + grapheme_width(grapheme)
                };
                if col >= skip && !is_tab {
                    text.push_str(grapheme);
                } else {
                    let blanks = end.saturating_sub(col.max(skip));
                    text.extend(std::iter::repeat_n(' ', blanks));
                }
                col = end;
            }
            Span::styled(text, span.style)
        })
        .collect();
    Line::from(spans)
}

/// The rows and columns of `view` that a panel of `inner` cells draws around `cursor`.
fn drawn_window(view: &ViewState, cursor: CursorCell, inner: Rect) -> (Range<usize>, Range<usize>) {
    let rows = drawn_cells(
        view.top_line(),
        cursor.row,
        view.visible_lines(),
        inner.height.into(),
    );
    let cols = drawn_cells(
        view.left_col(),
        cursor.col,
        view.visible_cols(),
        inner.width.into(),
    );
    (rows, cols)
}

/// Draw one editor panel: the part of `view` it has room for, around `cursor`.
fn render_panel(
    frame: &mut Frame,
    area: Rect,
    block: Block<'_>,
    lines: Vec<Line<'static>>,
    (view, cursor): (&ViewState, CursorCell),
    tab_width: TabWidth,
) {
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let (rows, cols) = drawn_window(view, cursor, inner);
    let text_area = Rect {
        width: u16::try_from(cols.len()).map_or(inner.width, |w| w.min(inner.width)),
        height: u16::try_from(rows.len()).map_or(inner.height, |h| h.min(inner.height)),
        ..inner
    };
    let visible: Vec<Line<'static>> = lines
        .into_iter()
        .skip(rows.start)
        .take(rows.len())
        .map(|line| visible_cells(line, tab_width, cols.start))
        .collect();
    // No `.wrap()`: a row that fills the panel exactly, plus a past-EOL cursor block, would
    // soft-wrap in one panel only and desync the two (#333).
    frame.render_widget(Paragraph::new(visible), text_area);
}

/// Render editor text with multi-cursor, multi-selection and diff highlighting.
///
/// Compares current state with target state and colors lines:
/// - Green: lines that match target
/// - Red: lines that differ from target
/// - Selection shown with blue background
/// - Primary cursor shown with white background
/// - Secondary cursors shown with cyan background
/// - Preview highlight shown with yellow/red background
pub(super) fn render_editor_with_diff(
    current_content: &str,
    target_content: &str,
    cursors: &[CursorInfo],
    selections: &[SelectionBounds],
    preview: Option<PreviewHighlight>,
) -> Vec<Line<'static>> {
    let preview_color = preview.map_or(Color::Yellow, |p| p.color());

    let current_lines: Vec<&str> = panel_lines(current_content, cursors).collect();
    let target_lines: Vec<&str> = target_content.lines().collect();

    current_lines
        .iter()
        .enumerate()
        .map(|(line_idx, &line_text)| {
            let matches_target = target_lines.get(line_idx).is_some_and(|&t| t == line_text);

            let line_color = if matches_target {
                Color::Green
            } else {
                Color::Red
            };

            // Gather cursors on this line
            let cursors_on_line: Vec<CursorInfo> = cursors
                .iter()
                .filter(|c| c.pos.row() == line_idx)
                .copied()
                .collect();

            // Multi-selection takes priority over the preview
            let line_has_any_selection = selections
                .iter()
                .any(|sel| line_has_selection(line_idx, sel));
            if line_has_any_selection {
                return render_line_with_multi_selection(
                    line_text,
                    line_idx,
                    line_color,
                    selections,
                    &cursors_on_line,
                );
            }

            let preview_positions = get_preview_positions(preview, line_idx);
            let has_cursors = !cursors_on_line.is_empty();
            let has_preview = !preview_positions.is_empty();

            if has_cursors || has_preview {
                render_line_with_multi_cursor(
                    line_text,
                    line_color,
                    &cursors_on_line,
                    &preview_positions,
                    preview_color,
                )
            } else {
                Line::from(Span::styled(
                    line_text.to_string(),
                    Style::default().fg(line_color),
                ))
            }
        })
        .collect()
}

/// Render a side-by-side editor view (current state vs target state)
///
/// This is the common layout used by both Training mode and Arcade mode.
/// Shows current state on the left with diff highlighting and cursor,
/// and target state on the right with selection highlighting.
///
/// # Arguments
///
/// * `frame` - Ratatui frame to render into
/// * `area` - Area to render the editor views
/// * `scenario` - The playable scenario providing state access
/// * `current_title` - Title for current state panel
/// * `target_title` - Title for target state panel
/// * `preview` - Optional preview highlight for surround replace
///
/// # Returns
///
/// The Target panel's outer `Rect`, so callers can bound overlays (e.g. the
/// key-history popup) to stay strictly inside it and never draw over its border.
pub(super) fn render_editor_pair<S: PlayableScenario + ?Sized>(
    frame: &mut Frame,
    area: Rect,
    scenario: &S,
    current_title: &str,
    target_title: &str,
    preview: Option<PreviewHighlight>,
) -> Rect {
    // Get state from trait methods
    let current_content = scenario.current_content();
    let target_content = scenario.target_content();

    let live = scenario.live();
    let cursors = cursor_infos(&live.drawn_cursors());

    // Get all current selections
    let selections = scenario.all_selections();

    let target_cursors = cursor_infos(&live.drawn_target_cursors());

    // Get all target selections
    let target_selections = scenario.all_target_selections();

    let [current_area, target_area] = editor_panels(area);
    let tab_width = live.language().rules().tab_width;
    let (view, cursor) = live.view_and_cursor();

    // Current state with multi-cursor and diff highlighting
    let current_lines = render_editor_with_diff(
        &current_content,
        &target_content,
        &cursors,
        &selections,
        preview,
    );
    render_panel(
        frame,
        current_area,
        Block::default()
            .title(current_title)
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Cyan)),
        current_lines,
        (view, cursor),
        tab_width,
    );

    // Target state with syntax highlighting and multi-cursor
    let target_lines = super::highlight::highlight_code_with_multi_cursor(
        &target_content,
        &target_cursors,
        &target_selections,
        scenario.language(),
    );
    let target_block = Block::default()
        .title(target_title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Green));
    // Both panels draw the same window, so that their lines and columns stay aligned, unless
    // the Target panel has a view of its own or that window leaves its cursor out.
    let target_cell = live.target_cursor_cell();
    let own_view = live.target_view();
    let target_window = own_view.as_ref().map_or_else(
        || {
            let (rows, cols) = drawn_window(view, cursor, target_block.inner(target_area));
            let shown = rows.contains(&target_cell.row)
                && cols.contains(&target_cell.col)
                && cols.contains(&target_cell.last_col);
            (view, if shown { cursor } else { target_cell })
        },
        |own| (own, target_cell),
    );
    render_panel(
        frame,
        target_area,
        target_block,
        target_lines,
        target_window,
        tab_width,
    );

    target_area
}

#[cfg(test)]
mod tests {
    use super::*;

    // ==================== visible_cells and panel_lines ====================

    fn cells(line: &str, skip: usize) -> String {
        visible_cells(Line::from(line.to_string()), TabWidth::FOUR, skip).to_string()
    }

    #[test]
    fn visible_cells_expands_tabs_to_their_stop() {
        assert_eq!(cells("\tab\tc", 0), "    ab  c");
        assert_eq!(cells("\tab", 2), "  ab");
    }

    #[test]
    fn visible_cells_blanks_a_wide_character_cut_by_the_edge() {
        assert_eq!(cells("\u{4e2d}\u{4e2d}a", 1), " \u{4e2d}a");
        assert_eq!(cells("\u{4e2d}a", 2), "a");
        assert_eq!(cells("ab", 5), "");
    }

    #[test]
    fn panel_lines_adds_the_empty_last_line_only_under_a_cursor() {
        let at = |row| {
            [CursorInfo {
                pos: Pos::new(row, 0),
                is_primary: true,
            }]
        };
        let lines = |content, row| panel_lines(content, &at(row)).collect::<Vec<_>>();

        assert_eq!(lines("a\n", 1), ["a", ""]);
        assert_eq!(lines("a\n", 0), ["a"]);
        assert_eq!(lines("", 0), [""]);
        assert_eq!(panel_lines("", &[]).count(), 0);
    }

    // ==================== PreviewHighlight::color tests ====================

    #[test]
    fn test_preview_highlight_color_replace() {
        let preview = PreviewHighlight {
            open: Pos::new(0, 0),
            close: Pos::new(0, 5),
            preview_type: PreviewType::Replace,
        };

        assert_eq!(preview.color(), Color::Yellow);
    }

    #[test]
    fn test_preview_highlight_color_delete() {
        let preview = PreviewHighlight {
            open: Pos::new(0, 0),
            close: Pos::new(0, 5),
            preview_type: PreviewType::Delete,
        };

        assert_eq!(preview.color(), Color::Red);
    }

    // ==================== get_preview_positions tests ====================

    #[test]
    fn test_get_preview_positions_open_bracket() {
        let preview = PreviewHighlight {
            open: Pos::new(0, 5),
            close: Pos::new(2, 10),
            preview_type: PreviewType::Replace,
        };

        // Line 0 should contain the open bracket position
        let positions = get_preview_positions(Some(preview), 0);
        assert_eq!(positions, vec![5]);
    }

    #[test]
    fn test_get_preview_positions_close_bracket() {
        let preview = PreviewHighlight {
            open: Pos::new(0, 5),
            close: Pos::new(2, 10),
            preview_type: PreviewType::Replace,
        };

        // Line 2 should contain the close bracket position
        let positions = get_preview_positions(Some(preview), 2);
        assert_eq!(positions, vec![10]);
    }

    #[test]
    fn test_get_preview_positions_both_on_same_line() {
        let preview = PreviewHighlight {
            open: Pos::new(0, 3),
            close: Pos::new(0, 8),
            preview_type: PreviewType::Delete,
        };

        // Line 0 should contain both bracket positions, sorted
        let positions = get_preview_positions(Some(preview), 0);
        assert_eq!(positions, vec![3, 8]);
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_get_preview_positions_none() {
        // When preview is None, should return empty vec
        let positions = get_preview_positions(None, 0);
        assert!(positions.is_empty());
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_get_preview_positions_middle_line() {
        let preview = PreviewHighlight {
            open: Pos::new(0, 5),
            close: Pos::new(3, 10),
            preview_type: PreviewType::Replace,
        };

        // Line 1 (middle line) should have no positions
        let positions = get_preview_positions(Some(preview), 1);
        assert!(positions.is_empty());

        // Line 2 (middle line) should also have no positions
        let positions = get_preview_positions(Some(preview), 2);
        assert!(positions.is_empty());
    }

    // ==================== PreviewHighlight::from_surround_char tests ====================

    #[test]
    fn test_preview_highlight_from_surround_char_found() {
        let content = "fn test(arg) { }";
        // Cursor inside parentheses
        let preview = PreviewHighlight::from_surround_char(
            content,
            Pos::new(0, 8),
            '(',
            PreviewType::Replace,
        );

        assert!(preview.is_some());
        let p = preview.unwrap();
        assert_eq!(p.open.col(), 7);
        assert_eq!(p.close.col(), 11);
        assert_eq!(p.preview_type, PreviewType::Replace);
    }

    #[test]
    fn test_preview_highlight_from_surround_char_not_found() {
        let content = "no brackets here";
        let preview =
            PreviewHighlight::from_surround_char(content, Pos::new(0, 5), '(', PreviewType::Delete);

        assert!(preview.is_none());
    }

    #[test]
    fn test_preview_highlight_from_surround_char_delete_type() {
        let content = "[item]";
        let preview =
            PreviewHighlight::from_surround_char(content, Pos::new(0, 2), '[', PreviewType::Delete);

        assert!(preview.is_some());
        let p = preview.unwrap();
        assert_eq!(p.preview_type, PreviewType::Delete);
        assert_eq!(p.color(), Color::Red);
    }

    // ==================== PreviewType equality tests ====================

    #[test]
    fn test_preview_type_equality() {
        assert_eq!(PreviewType::Replace, PreviewType::Replace);
        assert_eq!(PreviewType::Delete, PreviewType::Delete);
        assert_ne!(PreviewType::Replace, PreviewType::Delete);
    }

    // ==================== line_has_selection tests ====================

    #[test]
    fn test_line_has_selection_within_range() {
        let sel = SelectionBounds::new(Pos::new(1, 0), Pos::new(3, 5));

        assert!(!line_has_selection(0, &sel)); // Before selection
        assert!(line_has_selection(1, &sel)); // Start of selection
        assert!(line_has_selection(2, &sel)); // Middle of selection
        assert!(line_has_selection(3, &sel)); // End of selection
        assert!(!line_has_selection(4, &sel)); // After selection
    }

    #[test]
    fn test_line_has_selection_edge_case_end_col_zero() {
        let sel = SelectionBounds::new(Pos::new(1, 0), Pos::new(2, 0));

        // When end_col is 0, line 2 should NOT be considered selected
        assert!(line_has_selection(1, &sel));
        assert!(!line_has_selection(2, &sel));
    }

    // ==================== CursorInfo tests ====================

    #[test]
    fn test_cursor_info_primary_style() {
        let cursor = CursorInfo {
            pos: Pos::new(0, 5),
            is_primary: true,
        };
        let style = cursor.style();
        assert_eq!(style.bg, Some(Color::White));
        assert_eq!(style.fg, Some(Color::Black));
    }

    #[test]
    fn test_cursor_info_secondary_style() {
        let cursor = CursorInfo {
            pos: Pos::new(1, 3),
            is_primary: false,
        };
        let style = cursor.style();
        assert_eq!(style.bg, Some(Color::Cyan));
        assert_eq!(style.fg, Some(Color::Black));
    }

    // ==================== render_line_with_multi_cursor tests ====================

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_render_line_with_multi_cursor_single() {
        let cursors = vec![CursorInfo {
            pos: Pos::new(0, 5),
            is_primary: true,
        }];
        let line = render_line_with_multi_cursor(
            "hello world",
            Color::Green,
            &cursors,
            &[],
            Color::Yellow,
        );
        // Should produce spans with cursor styled at position 5
        assert!(!line.spans.is_empty());
    }

    #[test]
    fn test_render_line_with_multi_cursor_multiple() {
        let cursors = vec![
            CursorInfo {
                pos: Pos::new(0, 0),
                is_primary: true,
            },
            CursorInfo {
                pos: Pos::new(0, 5),
                is_primary: false,
            },
        ];
        let line = render_line_with_multi_cursor(
            "hello world",
            Color::Green,
            &cursors,
            &[],
            Color::Yellow,
        );
        // Should have spans for each character
        assert_eq!(line.spans.len(), 11); // "hello world" = 11 chars
    }

    #[test]
    fn test_render_line_with_multi_cursor_at_end() {
        let cursors = vec![CursorInfo {
            pos: Pos::new(0, 5),
            is_primary: true,
        }];
        // Cursor at col 5 on a line with only 5 chars (indices 0-4) should render block
        let line =
            render_line_with_multi_cursor("hello", Color::Green, &cursors, &[], Color::Yellow);
        // Should have 5 char spans + 1 block char for cursor at end
        assert_eq!(line.spans.len(), 6);
    }

    #[test]
    fn test_render_line_with_multi_cursor_primary_secondary() {
        let cursors = vec![
            CursorInfo {
                pos: Pos::new(0, 0),
                is_primary: true,
            },
            CursorInfo {
                pos: Pos::new(0, 2),
                is_primary: false,
            },
        ];
        let line = render_line_with_multi_cursor("abc", Color::Green, &cursors, &[], Color::Yellow);
        // Check that first and third chars have cursor styling
        assert_eq!(line.spans.len(), 3);
        // First span (primary cursor) should have white background
        assert_eq!(line.spans[0].style.bg, Some(Color::White));
        // Third span (secondary cursor) should have cyan background
        assert_eq!(line.spans[2].style.bg, Some(Color::Cyan));
    }

    // ==================== render_line_with_multi_selection tests ====================

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_render_line_with_multi_selection_single() {
        let selections = vec![SelectionBounds::new(Pos::new(0, 2), Pos::new(0, 5))];
        let line =
            render_line_with_multi_selection("hello world", 0, Color::Green, &selections, &[]);
        // Should highlight chars at indices 2, 3, 4
        assert!(!line.spans.is_empty());
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_render_line_with_multi_selection_overlapping() {
        let selections = vec![
            SelectionBounds::new(Pos::new(0, 0), Pos::new(0, 5)),
            SelectionBounds::new(Pos::new(0, 3), Pos::new(0, 8)),
        ];
        let line =
            render_line_with_multi_selection("hello world", 0, Color::Green, &selections, &[]);
        // Overlapping selections (0-5 and 3-8) should merge to highlight 0-8
        // Check that we have spans with proper styling
        assert!(!line.spans.is_empty());
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_render_line_with_multi_selection_spanning_lines() {
        // Selection from row 0 to row 2
        let selections = vec![SelectionBounds::new(Pos::new(0, 3), Pos::new(2, 5))];

        // Line 0: should highlight from col 3 to end
        let line0 = render_line_with_multi_selection("hello", 0, Color::Green, &selections, &[]);
        assert!(!line0.spans.is_empty());

        // Line 1: should highlight entire line (0 to end)
        let line1 = render_line_with_multi_selection("world", 1, Color::Green, &selections, &[]);
        assert!(!line1.spans.is_empty());

        // Line 2: should highlight from 0 to col 5
        let line2 = render_line_with_multi_selection("test", 2, Color::Green, &selections, &[]);
        assert!(!line2.spans.is_empty());
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_render_line_with_multi_selection_no_selection_on_line() {
        let selections = vec![SelectionBounds::new(Pos::new(2, 0), Pos::new(3, 5))];
        // Line 0 is not in the selection range (2-3)
        let line = render_line_with_multi_selection("hello", 0, Color::Green, &selections, &[]);
        // Should render with normal styling (no selection highlight)
        assert!(!line.spans.is_empty());
        // All spans should have green foreground (no selection background)
        for span in &line.spans {
            assert_eq!(span.style.fg, Some(Color::Green));
            assert!(span.style.bg.is_none());
        }
    }

    // ==================== grapheme clusters (#781) ====================

    /// The text and the background of each span.
    fn drawn(line: &Line<'static>) -> Vec<(String, Option<Color>)> {
        line.spans
            .iter()
            .map(|span| (span.content.to_string(), span.style.bg))
            .collect()
    }

    fn cursor_at(col: usize) -> [CursorInfo; 1] {
        [CursorInfo {
            pos: Pos::new(0, col),
            is_primary: true,
        }]
    }

    fn span(text: &str, bg: Option<Color>) -> (String, Option<Color>) {
        (text.to_string(), bg)
    }

    #[test]
    fn a_cursor_on_any_char_of_a_cluster_styles_the_whole_cluster() {
        for col in [1, 2] {
            let line = render_line_with_multi_cursor(
                "\te\u{301}x",
                Color::Red,
                &cursor_at(col),
                &[],
                Color::Yellow,
            );
            assert_eq!(
                drawn(&line),
                [
                    span("\t", None),
                    span("e\u{301}", Some(Color::White)),
                    span("x", None)
                ]
            );
        }
    }

    #[test]
    fn columns_after_a_cluster_still_count_its_chars() {
        let line = render_line_with_multi_cursor(
            "e\u{301}x",
            Color::Red,
            &cursor_at(2),
            &[],
            Color::Yellow,
        );
        assert_eq!(
            drawn(&line),
            [span("e\u{301}", None), span("x", Some(Color::White))]
        );
    }

    #[test]
    fn a_selection_of_part_of_a_cluster_styles_the_whole_cluster() {
        let selections = [SelectionBounds::new(Pos::new(0, 1), Pos::new(0, 2))];
        let line = render_line_with_multi_selection("e\u{301}x", 0, Color::Red, &selections, &[]);
        assert_eq!(
            drawn(&line),
            [
                span("e\u{301}", Some(super::super::SELECTION_BG_COLOR)),
                span("x", None)
            ]
        );
    }

    // ==================== render_editor_pair panel-width regression tests (#192) ====================
    //
    // Percentage(50)/Percentage(50) used to hand the odd leftover column to one panel
    // unpredictably, so Current/Target wrapped the same line differently and desynced
    // their rendered rows. These tests pin the invariant that both panels always get
    // identical widths. Odd widths are the load-bearing case (see the odd-width test
    // below); even widths are a baseline sanity check only.

    fn render_editor_pair_buffer(area_width: u16) -> ratatui::buffer::Buffer {
        use crate::game::GameSession;
        use crate::testing::ScenarioBuilder;
        use ratatui::{Terminal, backend::TestBackend};

        let scenario = ScenarioBuilder::new()
            .id("panel_width_test")
            .setup_content("fn calculate_total(prices: &[f64]) -> f64 {\n")
            .target_content("fn calculate_total(prices: &[f64]) -> f64 {\n")
            .build();
        let session = GameSession::new(scenario).unwrap();

        let backend = TestBackend::new(area_width, 10);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                render_editor_pair(frame, area, &session, " Current ", " Target ", None);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    /// Scans the top border row for the `┌`/`┐` corners of both panels and returns
    /// their widths in left-to-right (Current, Target) order.
    fn top_border_panel_widths(buffer: &ratatui::buffer::Buffer) -> (u16, u16) {
        let width = buffer.area.width;
        let mut corners = Vec::new();
        for x in 0..width {
            let symbol = buffer[(x, 0)].symbol();
            if symbol == "┌" || symbol == "┐" {
                corners.push(x);
            }
        }
        assert_eq!(
            corners.len(),
            4,
            "expected exactly 2 top-left + 2 top-right border corners on row 0, found at columns {corners:?}"
        );
        let current_width = corners[1] - corners[0] + 1;
        let target_width = corners[3] - corners[2] + 1;
        (current_width, target_width)
    }

    #[test]
    fn test_render_editor_pair_panels_have_equal_width_at_odd_terminal_widths() {
        // ODD widths are the only case that distinguishes the fix from the old
        // Percentage(50)/Percentage(50) split: at EVEN widths both implementations
        // divide evenly and this assertion would pass either way - it is the odd-width
        // case that actually exercises the leftover-column handling.
        for area_width in [41u16, 43, 81, 89, 91, 99, 121, 201] {
            assert!(area_width % 2 == 1, "test bug: {area_width} is not odd");
            let buffer = render_editor_pair_buffer(area_width);
            let (current_width, target_width) = top_border_panel_widths(&buffer);
            assert_eq!(
                current_width, target_width,
                "Current/Target panel widths differ at odd terminal width {area_width}: \
                 current={current_width}, target={target_width}"
            );
        }
    }

    #[test]
    fn test_render_editor_pair_panels_have_equal_width_at_even_terminal_widths() {
        // EVEN widths split evenly under both the old and new implementations, so this
        // is a baseline sanity check, not a regression test for #192 by itself -
        // the odd-width test above is what actually catches a reverted fix.
        for area_width in [20u16, 42, 80, 90, 100, 200] {
            assert!(area_width % 2 == 0, "test bug: {area_width} is not even");
            let buffer = render_editor_pair_buffer(area_width);
            let (current_width, target_width) = top_border_panel_widths(&buffer);
            assert_eq!(
                current_width, target_width,
                "Current/Target panel widths differ at even terminal width {area_width}: \
                 current={current_width}, target={target_width}"
            );
        }
    }

    #[test]
    fn test_render_editor_pair_odd_width_regression_91() {
        // Direct regression test for the exact live-tester repro from issue #192:
        // total terminal width 91 (editor area 89 cols) -> Current inner width 43,
        // Target inner width 42 under the old Percentage(50)/Percentage(50) split.
        let buffer = render_editor_pair_buffer(91);
        let (current_width, target_width) = top_border_panel_widths(&buffer);
        assert_eq!(
            current_width, target_width,
            "issue #192 regressed: Current={current_width}, Target={target_width} at width 91"
        );
    }

    /// Draw the pair as the app does: the view sized to the panel first.
    fn draw_fitted(
        mut session: crate::game::GameSession,
        width: u16,
        height: u16,
    ) -> ratatui::buffer::Buffer {
        use ratatui::{Terminal, backend::TestBackend};

        if let Some(panel) = crate::ui::layout::editor_panel_size(Rect::new(0, 0, width, height)) {
            session.fit_view(panel);
        }
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                render_editor_pair(frame, area, &session, " Current ", " Target ", None);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    // ==================== render_editor_pair cursor-past-EOL wrap desync regression (#333) ====================

    #[test]
    fn test_render_editor_pair_cursor_past_eol_at_panel_width_does_not_desync_rows() {
        use crate::game::{GameSession, SessionAfterAction};
        use crate::testing::ScenarioBuilder;

        // Even area width so half_width divides exactly; inner content width per panel is
        // half_width - 2 (borders). Craft the first line to exactly fill that inner width so
        // appending the past-EOL cursor block character (see `render_line_with_multi_cursor`)
        // makes Current's row one cell wider than Target's - the exact condition that used
        // to make `Wrap` soft-wrap Current but not Target and desync every following row.
        let area_width = 42u16;
        let inner_width = (area_width / 2 - 2) as usize;
        let first_line = "x".repeat(inner_width);
        // The past-EOL cursor keeps the 5-column margin, which scrolls 6 columns here; the
        // second line is padded so that its marker survives the shared scroll.
        let second_line = format!("{}second", "-".repeat(6));
        let content = format!("{first_line}\n{second_line}\n");

        let scenario = ScenarioBuilder::new()
            .id("panel_wrap_desync_test")
            .setup_content(content.clone())
            .target_content(content)
            .build();
        let session = GameSession::new(scenario).unwrap();

        // "A" (append at end of line) puts the cursor at col == line length, i.e. past-EOL.
        let session = match session.record_action("A").unwrap() {
            SessionAfterAction::StillActive(session) => session,
            SessionAfterAction::Completed(_) => panic!("expected session to remain active"),
        };
        assert_eq!(session.all_cursors(), vec![Pos::new(0, inner_width)]);

        let buffer = draw_fitted(session, area_width, 10);

        // Row 0 is the top border, row 1 is the first content line; "second" must land on
        // row 2 in BOTH panels. Before the fix, Current's soft-wrapped first line pushed
        // "second" down to row 3 in Current only, desyncing it from Target.
        let row_containing = |x_start: u16, x_end: u16, text: &str| -> Option<u16> {
            (0..buffer.area.height).find(|&y| {
                (x_start..x_end)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    .contains(text)
            })
        };

        let half_width = area_width / 2;
        let current_second_row =
            row_containing(0, half_width, "second").expect("\"second\" not found in Current panel");
        let target_second_row = row_containing(half_width, area_width, "second")
            .expect("\"second\" not found in Target panel");

        assert_eq!(
            current_second_row, 2,
            "Current panel wrapped the cursor-past-EOL line into an extra row"
        );
        assert_eq!(
            current_second_row, target_second_row,
            "Current/Target rows desynced: current has 'second' at row {current_second_row}, \
             target at row {target_second_row}"
        );
    }

    // ==================== render_editor_pair horizontal follow-cursor scroll (#333 S1) ====================

    #[test]
    fn test_render_editor_pair_long_line_scrolls_to_keep_cursor_visible() {
        use crate::game::{GameSession, SessionAfterAction};
        use crate::testing::ScenarioBuilder;

        // First line is longer than the panel's inner width, so without horizontal scroll
        // the truncated tail (including a past-EOL cursor placed there) would be invisible.
        // The second line is a distinct marker long enough to survive the resulting shift
        // (the shared h_off scrolls every row, not just the cursor's).
        let area_width = 42u16;
        let inner_width = (area_width / 2 - 2) as usize;
        let first_line = "x".repeat(inner_width + 8);
        let second_line = "second_line_marker_0123456789";
        let content = format!("{first_line}\n{second_line}\n");

        let scenario = ScenarioBuilder::new()
            .id("panel_long_line_scroll_test")
            .setup_content(content.clone())
            .target_content(content)
            // Inside the scrolled view, so that both panels draw one window.
            .target_cursor(0, inner_width)
            .build();
        let session = GameSession::new(scenario).unwrap();

        // "A" (append at end of line) puts the cursor past-EOL, beyond the inner width.
        let session = match session.record_action("A").unwrap() {
            SessionAfterAction::StillActive(session) => session,
            SessionAfterAction::Completed(_) => panic!("expected session to remain active"),
        };
        let cursor_col = inner_width + 8;
        assert_eq!(session.all_cursors(), vec![Pos::new(0, cursor_col)]);

        let buffer = draw_fitted(session, area_width, 10);

        // Rows must still stay in sync between the two panels even though the first line
        // overruns the panel width - no wrap means row count is unaffected by scrolling.
        // The shared h_off shifts the second line too, so search for its visible remainder
        // rather than the full marker text.
        let h_off = cursor_col - (inner_width - 1 - 5);
        // Clip to the visible window: content past `inner_width` columns from `h_off` is
        // truncated (no wrap), so searching for more than that would never be found.
        let visible_end = (h_off + inner_width).min(second_line.len());
        let expected_second = &second_line[h_off.min(second_line.len())..visible_end];
        assert!(
            !expected_second.is_empty(),
            "test bug: second_line_marker too short to survive h_off={h_off}"
        );

        let half_width = area_width / 2;
        let row_containing = |x_start: u16, x_end: u16, text: &str| -> Option<u16> {
            (0..buffer.area.height).find(|&y| {
                (x_start..x_end)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    .contains(text)
            })
        };
        let current_second_row = row_containing(0, half_width, expected_second)
            .unwrap_or_else(|| panic!("{expected_second:?} not found in Current panel"));
        let target_second_row = row_containing(half_width, area_width, expected_second)
            .unwrap_or_else(|| panic!("{expected_second:?} not found in Target panel"));
        assert_eq!(
            current_second_row, target_second_row,
            "Current/Target rows desynced with a long first line: current row \
             {current_second_row}, target row {target_second_row}"
        );

        // The past-EOL cursor block must actually be rendered on screen, 5 columns short of
        // the right edge.
        let local_col = cursor_col - h_off;
        assert_eq!(local_col, inner_width - 6);
        let cursor_x = 1 + u16::try_from(local_col).expect("column fits in u16"); // +1 for the left border
        let cursor_y = 1u16; // row 0 is the top border, row 1 is the first content line
        assert_eq!(
            buffer[(cursor_x, cursor_y)].symbol(),
            "\u{2588}",
            "past-EOL cursor block not visible at expected column {cursor_x} - \
             horizontal scroll did not bring it into view"
        );
    }

    /// The cell of the Current panel drawn as the primary cursor.
    fn current_cursor_cell(buffer: &ratatui::buffer::Buffer) -> Option<&str> {
        (0..buffer.area.height)
            .flat_map(|y| (0..buffer.area.width / 2).map(move |x| (x, y)))
            .find(|&cell| buffer[cell].bg == Color::White)
            .map(|cell| buffer[cell].symbol())
    }

    #[test]
    fn test_render_editor_pair_shows_the_cursor_in_the_middle_of_a_wide_line() {
        use crate::game::{GameSession, SessionAfterAction};
        use crate::testing::ScenarioBuilder;

        // Motions that leave a point cursor and motions that leave a selection, both ways.
        let wide = "\u{4e2d}".repeat(50);
        for (keys, expected) in [
            ("50l", "Z"),
            ("fZ", "Z"),
            ("tZ", "\u{4e2d}"),
            ("vfZ", "Z"),
            ("glFZ", "Z"),
        ] {
            for prefix in ["", "a"] {
                let content = format!("{prefix}{wide}Z{wide}");
                let scenario = ScenarioBuilder::new()
                    .id("panel_wide_line_cursor_test")
                    .setup_content(content)
                    .target_content("never reached")
                    .build();
                let mut session = GameSession::new(scenario).unwrap();
                let steps: &[&str] = match (keys, prefix) {
                    ("50l", "a") => &["51l"],
                    ("vfZ", _) => &["v", "fZ"],
                    ("glFZ", _) => &["gl", "FZ"],
                    _ => &[keys],
                };
                for step in steps {
                    session = match session.record_action(*step).unwrap() {
                        SessionAfterAction::StillActive(session) => session,
                        SessionAfterAction::Completed(_) => panic!("{keys} completed"),
                    };
                }

                let buffer = draw_fitted(session, 80, 10);

                assert_eq!(
                    current_cursor_cell(&buffer),
                    Some(expected),
                    "{prefix:?} {keys}"
                );
            }
        }
    }

    #[test]
    fn test_render_editor_pair_shows_the_cursor_of_an_emptied_document() {
        use crate::game::{GameSession, SessionAfterAction};
        use crate::testing::ScenarioBuilder;

        let scenario = ScenarioBuilder::new()
            .id("panel_empty_document_cursor_test")
            .setup_content("abc")
            .target_content("never reached")
            .build();
        let mut session = GameSession::new(scenario).unwrap();
        for keys in ["%", "d"] {
            session = match session.record_action(keys).unwrap() {
                SessionAfterAction::StillActive(session) => session,
                SessionAfterAction::Completed(_) => panic!("{keys} completed"),
            };
        }
        assert_eq!(session.current_content(), "");

        let buffer = draw_fitted(session, 80, 10);

        assert_eq!(current_cursor_cell(&buffer), Some("\u{2588}"));
    }

    /// The Target panel row holding the primary cursor, and the panel's whole text.
    fn target_panel(buffer: &ratatui::buffer::Buffer) -> (Option<String>, String) {
        let columns = buffer.area.width / 2..buffer.area.width;
        let text = |y| {
            columns
                .clone()
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        };
        let cursor_row = (0..buffer.area.height)
            .find(|&y| columns.clone().any(|x| buffer[(x, y)].bg == Color::White))
            .map(text);
        (
            cursor_row,
            (0..buffer.area.height)
                .map(text)
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    #[test]
    fn test_render_editor_pair_target_window_follows_a_target_cursor_outside_the_view() {
        use crate::game::GameSession;
        use crate::testing::ScenarioBuilder;

        let tall = (0..30)
            .map(|i| format!("line{i:02}"))
            .collect::<Vec<_>>()
            .join("\n");
        let wide = format!("start{}mark", "-".repeat(150));
        let draw = |content: &str, target: (usize, usize)| {
            let mut scenario = ScenarioBuilder::new()
                .id("panel_target_window_test")
                .setup_content(content)
                .target_content(content)
                .target_cursor(target.0, target.1)
                .build();
            scenario.metadata.view.rows = std::num::NonZeroU16::new(24);
            draw_fitted(GameSession::new(scenario).unwrap(), 80, 40)
        };

        // Below the pinned 24 rows of a taller panel.
        let (cursor_row, _) = target_panel(&draw(&tall, (29, 0)));
        assert!(cursor_row.is_some_and(|row| row.contains("line29")));

        // Past the right edge.
        let (cursor_row, _) = target_panel(&draw(&wide, (0, 155)));
        assert!(cursor_row.is_some_and(|row| row.contains("mark")));

        // Inside the view, in its bottom margin: both panels keep one window.
        let (cursor_row, text) = target_panel(&draw(&tall, (22, 0)));
        assert!(cursor_row.is_some_and(|row| row.contains("line22")));
        assert!(text.contains("line00") && !text.contains("line24"));
    }

    #[test]
    fn test_render_editor_pair_target_window_holds_a_target_cursor_the_shared_one_leaves_out() {
        use crate::game::GameSession;
        use crate::testing::ScenarioBuilder;

        let tall = (0..30)
            .map(|i| format!("line{i:02}"))
            .collect::<Vec<_>>()
            .join("\n");
        let long = format!("start{}mark", "-".repeat(150));
        let wide = "\u{4e2d}".repeat(40);
        // 7 rows and 37 columns, as on the Task screen at 80x24.
        let draw = |content: &str, target: (usize, usize), rows, cols| {
            let mut scenario = ScenarioBuilder::new()
                .id("panel_target_drawn_window_test")
                .setup_content(content)
                .target_content(content)
                .target_cursor(target.0, target.1)
                .build();
            scenario.metadata.view.rows = std::num::NonZeroU16::new(rows);
            scenario.metadata.view.cols = std::num::NonZeroU16::new(cols);
            draw_fitted(GameSession::new(scenario).unwrap(), 78, 9)
        };

        // Inside the 24 rows of the view, below the 7 the Current cursor selects.
        let (cursor_row, _) = target_panel(&draw(&tall, (15, 0), 24, 37));
        assert!(cursor_row.is_some_and(|row| row.contains("line15")));

        // Inside the 200 columns of the view, right of the 37 drawn.
        let (cursor_row, _) = target_panel(&draw(&long, (0, 155), 24, 200));
        assert!(cursor_row.is_some_and(|row| row.contains("mark")));

        // A wide character whose second cell is past the last drawn column.
        let (cursor_row, _) = target_panel(&draw(&wide, (0, 18), 24, 37));
        assert!(cursor_row.is_some());
    }

    // ==================== render_editor_pair vertical follow-cursor scroll (#339) ====================

    fn line_visible(
        buffer: &ratatui::buffer::Buffer,
        x_start: u16,
        x_end: u16,
        text: &str,
    ) -> bool {
        (0..buffer.area.height).any(|y| {
            (x_start..x_end)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                .contains(text)
        })
    }

    fn render_tall_document_buffer(
        total_lines: usize,
        cursor_row: usize,
        area_width: u16,
        area_height: u16,
    ) -> ratatui::buffer::Buffer {
        let lines: Vec<String> = (0..total_lines).map(|i| format!("line{i}")).collect();
        render_buffer_with_lines(&lines, Pos::new(cursor_row, 0), area_width, area_height)
    }

    fn render_buffer_with_lines(
        lines: &[String],
        cursor: Pos,
        area_width: u16,
        area_height: u16,
    ) -> ratatui::buffer::Buffer {
        use crate::testing::ScenarioBuilder;

        let content = lines
            .iter()
            .map(|l| format!("{l}\n"))
            .collect::<Vec<_>>()
            .concat();
        let scenario = ScenarioBuilder::new()
            .id("vertical_scroll_test")
            .setup_content(content.clone())
            .setup_cursor(cursor.row(), cursor.col())
            .target_content(content)
            // Inside the view, so that both panels draw one window.
            .target_cursor(cursor.row(), cursor.col() + 1)
            .build();
        let session = crate::game::GameSession::new(scenario).unwrap();

        draw_fitted(session, area_width, area_height)
    }

    #[test]
    fn test_render_editor_pair_short_document_does_not_scroll() {
        // Document fits entirely within the pane, so line0 (the first line) must stay visible.
        let buffer = render_tall_document_buffer(5, 0, 60, 12);
        let half_width = 60 / 2;
        assert!(line_visible(&buffer, 0, half_width, "line0"));
        assert!(line_visible(&buffer, half_width, 60, "line0"));
    }

    #[test]
    fn test_render_editor_pair_tall_document_scrolls_down_to_follow_cursor() {
        // 10 inner rows keep 5 lines below the cursor: row 25 puts line21 at the top.
        let area_width = 60u16;
        let area_height = 12u16;
        let buffer = render_tall_document_buffer(30, 25, area_width, area_height);
        let half_width = area_width / 2;

        assert!(
            !line_visible(&buffer, 0, half_width, "line20"),
            "line20 must have scrolled out of view"
        );
        assert!(
            line_visible(&buffer, 0, half_width, "line21"),
            "line21 must be the top visible line"
        );
        assert!(
            line_visible(&buffer, 0, half_width, "line25"),
            "cursor's line (line25) must be visible after scrolling"
        );
        assert!(
            line_visible(&buffer, half_width, area_width, "line21"),
            "Target panel must scroll in sync with Current"
        );
    }

    #[test]
    fn test_render_editor_pair_cursor_at_last_line_leaves_blank_rows_below() {
        // As in hx, the view is not clamped to the document: the margin above row 14 is 4
        // lines, so line10 is at the top and the rows after line14 stay blank.
        let area_width = 60u16;
        let area_height = 12u16;
        let buffer = render_tall_document_buffer(15, 14, area_width, area_height);
        let half_width = area_width / 2;

        assert!(line_visible(&buffer, 0, half_width, "line14"));
        assert!(line_visible(&buffer, 0, half_width, "line10"));
        assert!(!line_visible(&buffer, 0, half_width, "line9"));
    }

    #[test]
    fn test_render_editor_pair_cursor_within_first_screen_has_no_offset() {
        // Row 3 keeps the margins without scrolling, so line0 must remain at the top.
        let buffer = render_tall_document_buffer(30, 3, 60, 12);
        let half_width = 60 / 2;
        assert!(line_visible(&buffer, 0, half_width, "line0"));
        assert!(line_visible(&buffer, half_width, 60, "line0"));
    }

    #[test]
    fn test_render_editor_pair_vertical_scroll_boundary_stays_at_zero() {
        // 10 inner rows, 5 kept below the cursor: row 4 is the last that does not scroll.
        let buffer = render_tall_document_buffer(30, 4, 60, 12);
        let half_width = 60 / 2;
        assert!(line_visible(&buffer, 0, half_width, "line0"));
    }

    #[test]
    fn test_render_editor_pair_vertical_scroll_boundary_flips_to_one() {
        // Row 5 is the first that scrolls, by one line: rows [1, 10]. "line10" (not "line1",
        // a substring of it) pins the top edge.
        let buffer = render_tall_document_buffer(30, 5, 60, 12);
        let half_width = 60 / 2;
        assert!(
            !line_visible(&buffer, 0, half_width, "line0"),
            "line0 must have scrolled out of view"
        );
        assert!(
            line_visible(&buffer, 0, half_width, "line10"),
            "line10 must be the last visible line (window is exactly [1, 10])"
        );
        assert!(
            !line_visible(&buffer, 0, half_width, "line11"),
            "line11 must not be visible yet (window is exactly [1, 10])"
        );
    }

    #[test]
    fn test_render_editor_pair_degenerate_two_row_pane_does_not_panic() {
        // area_height 2 collapses panel_inner_height to 0 (saturating_sub) - a #321-style
        // underflow risk for the same file. Rendering must complete without panicking.
        let buffer = render_tall_document_buffer(30, 15, 60, 2);
        assert_eq!(buffer.area.height, 2);
    }

    #[test]
    fn test_render_editor_pair_scrolls_both_axes_simultaneously() {
        // A long line far down a tall document forces both h_off and v_off nonzero at once;
        // the two offsets are computed independently and passed as one `.scroll()` tuple, so
        // this pins that they compose correctly rather than one clobbering the other.
        let area_width = 42u16;
        let area_height = 12u16; // panel_inner_width = 19, panel_inner_height = 10
        let inner_width = 19usize;

        let head = "HEADMARK_";
        let pad = "a".repeat(inner_width);
        let tail = "_TAILMARK";
        let long_line = format!("{head}{pad}{tail}");
        let cursor_col = long_line.len() - 1; // last char, well past inner_width

        let mut lines: Vec<String> = (0..30).map(|i| format!("line{i}")).collect();
        lines[25] = long_line;

        let buffer =
            render_buffer_with_lines(&lines, Pos::new(25, cursor_col), area_width, area_height);
        let half_width = area_width / 2;

        assert!(
            !line_visible(&buffer, 0, half_width, "line19"),
            "vertical scroll must have occurred (line19 out of view)"
        );
        assert!(
            !line_visible(&buffer, 0, half_width, "HEADMARK"),
            "horizontal scroll must have occurred (line start scrolled out of view)"
        );
        assert!(
            line_visible(&buffer, 0, half_width, "_TAILMARK"),
            "cursor's tail marker must be visible after both scrolls are applied"
        );
    }
}
