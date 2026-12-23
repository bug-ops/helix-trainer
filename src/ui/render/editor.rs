//! Editor text rendering with cursor and selection

use super::helpers::find_surrounding_brackets;
use crate::game::PlayableScenario;
use crate::helix::{Pos, SelectionBounds};
use helix_core::unicode::segmentation::UnicodeSegmentation;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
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

    // Cursors at end of line
    let line_len = line_text.chars().count();
    for cursor in cursors.iter().filter(|c| c.pos.col() >= line_len) {
        spans.push(Span::styled("\u{2588}".to_string(), cursor.style()));
    }

    Line::from(spans)
}

/// Render a line with multiple selections.
///
/// Handles overlapping selections by using a `HashSet` to track highlighted columns.
fn render_line_with_multi_selection(
    line_text: &str,
    line_idx: usize,
    line_color: Color,
    selections: &[SelectionBounds],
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

    let spans: Vec<Span<'static>> = clusters(line_text)
        .map(|(mut cols, cluster)| {
            let style = if cols.any(|col| highlighted_cols.contains(&col)) {
                Style::default()
                    .bg(super::SELECTION_BG_COLOR)
                    .fg(Color::White)
            } else {
                Style::default().fg(line_color)
            };
            Span::styled(cluster.to_string(), style)
        })
        .collect();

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

    let current_lines: Vec<&str> = current_content.lines().collect();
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

            // Multi-selection takes priority
            let line_has_any_selection = selections
                .iter()
                .any(|sel| line_has_selection(line_idx, sel));
            if line_has_any_selection {
                return render_line_with_multi_selection(
                    line_text, line_idx, line_color, selections,
                );
            }

            // Gather cursors on this line
            let cursors_on_line: Vec<CursorInfo> = cursors
                .iter()
                .filter(|c| c.pos.row() == line_idx)
                .copied()
                .collect();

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

    // Get all current cursors and build CursorInfo list
    let all_cursor_positions = scenario.all_cursors();
    let cursors: Vec<CursorInfo> = all_cursor_positions
        .iter()
        .enumerate()
        .map(|(idx, &pos)| CursorInfo {
            pos,
            is_primary: idx == 0, // First cursor is primary
        })
        .collect();

    // Get all current selections
    let selections = scenario.all_selections();

    // Get all target cursors and build CursorInfo list
    let all_target_cursor_positions = scenario.all_target_cursors();
    let target_cursors: Vec<CursorInfo> = all_target_cursor_positions
        .iter()
        .enumerate()
        .map(|(idx, &pos)| CursorInfo {
            pos,
            is_primary: idx == 0, // First cursor is primary
        })
        .collect();

    // Get all target selections
    let target_selections = scenario.all_target_selections();

    // Split into two columns of guaranteed-equal width. Percentage(50)/Percentage(50)
    // hands the leftover column to one side unpredictably on odd widths (#192). Equal
    // widths still matter with no wrapping (see below): they keep the truncation cutoff
    // and the horizontal-scroll offset identical in both panels, so columns stay aligned
    // between Current and Target. A middle spacer of the (0 or 1) leftover column keeps
    // both sides equal instead.
    let half_width = area.width / 2;
    let spare_width = area.width - half_width * 2;
    let editor_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(half_width),
            Constraint::Length(spare_width),
            Constraint::Length(half_width),
        ])
        .split(area);
    let current_area = editor_chunks[0];
    let target_area = editor_chunks[2];

    // Current state with multi-cursor and diff highlighting
    let current_lines = render_editor_with_diff(
        &current_content,
        &target_content,
        &cursors,
        &selections,
        preview,
    );
    // No `.wrap()`: Current/Target cursors sit on different rows by construction, so a row
    // whose length (including an appended past-EOL cursor block, see
    // `render_line_with_multi_cursor`) exactly fills the panel's inner width would soft-wrap
    // in one panel but not the other, desyncing every subsequent row between the two panels
    // (#333). Truncating instead guarantees one rendered row per logical line in both panels;
    // the horizontal scroll below keeps the truncated part reachable instead of hiding it
    // (and the cursor with it) with no indicator.
    //
    // `h_off` is derived from the Current panel's primary cursor column and applied to BOTH
    // panels identically, so a line that runs past the panel's inner width scrolls into view
    // around the cursor while keeping Current/Target columns aligned.
    let panel_inner_width = current_area.width.saturating_sub(2) as usize;
    let primary_cursor_col = cursors
        .iter()
        .find(|c| c.is_primary)
        .map_or(0, |c| c.pos.col());
    let h_off: u16 = if primary_cursor_col < panel_inner_width {
        0
    } else {
        let raw = primary_cursor_col.saturating_sub(panel_inner_width) + 1;
        u16::try_from(raw).unwrap_or(u16::MAX)
    };

    // `v_off` centers the Current panel's primary cursor row in the viewport (rather than
    // pinning it to the pane's last row), so scrolling past a page boundary moves the cursor
    // within the pane the way a real editor does instead of gluing it to the bottom edge while
    // text slides underneath (#339). Applied to BOTH panels so their line indices stay aligned,
    // mirroring `h_off`. Clamped to `total_lines.saturating_sub(inner_height)` - the cursor row
    // reported by the simulator can be one past the last line rendered by `current_lines()`
    // (a trailing `\n` makes `Rope::char_to_line` report a phantom final row that `str::lines()`
    // drops), so this clamp is required for correctness, not just polish.
    let panel_inner_height = current_area.height.saturating_sub(2) as usize;
    let primary_cursor_row = cursors
        .iter()
        .find(|c| c.is_primary)
        .map_or(0, |c| c.pos.row());
    let max_v_offset = current_lines.len().saturating_sub(panel_inner_height);
    let v_off_raw = primary_cursor_row
        .saturating_sub(panel_inner_height / 2)
        .min(max_v_offset);
    let v_off: u16 = u16::try_from(v_off_raw).unwrap_or(u16::MAX);

    let current = Paragraph::new(current_lines)
        .block(
            Block::default()
                .title(current_title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan)),
        )
        .scroll((v_off, h_off));
    frame.render_widget(current, current_area);

    // Target state with syntax highlighting and multi-cursor
    let target_lines = super::highlight::highlight_code_with_multi_cursor(
        &target_content,
        &target_cursors,
        &target_selections,
        scenario.language(),
    );
    let target = Paragraph::new(target_lines)
        .block(
            Block::default()
                .title(target_title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Green)),
        )
        .scroll((v_off, h_off));
    frame.render_widget(target, target_area);

    target_area
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let line = render_line_with_multi_selection("hello world", 0, Color::Green, &selections);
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
        let line = render_line_with_multi_selection("hello world", 0, Color::Green, &selections);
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
        let line0 = render_line_with_multi_selection("hello", 0, Color::Green, &selections);
        assert!(!line0.spans.is_empty());

        // Line 1: should highlight entire line (0 to end)
        let line1 = render_line_with_multi_selection("world", 1, Color::Green, &selections);
        assert!(!line1.spans.is_empty());

        // Line 2: should highlight from 0 to col 5
        let line2 = render_line_with_multi_selection("test", 2, Color::Green, &selections);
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
        let line = render_line_with_multi_selection("hello", 0, Color::Green, &selections);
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
        let line = render_line_with_multi_selection("e\u{301}x", 0, Color::Red, &selections);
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

    // ==================== render_editor_pair cursor-past-EOL wrap desync regression (#333) ====================

    #[test]
    fn test_render_editor_pair_cursor_past_eol_at_panel_width_does_not_desync_rows() {
        use crate::game::{GameSession, SessionAfterAction};
        use crate::testing::ScenarioBuilder;
        use ratatui::{Terminal, backend::TestBackend};

        // Even area width so half_width divides exactly; inner content width per panel is
        // half_width - 2 (borders). Craft the first line to exactly fill that inner width so
        // appending the past-EOL cursor block character (see `render_line_with_multi_cursor`)
        // makes Current's row one cell wider than Target's - the exact condition that used
        // to make `Wrap` soft-wrap Current but not Target and desync every following row.
        let area_width = 42u16;
        let inner_width = (area_width / 2 - 2) as usize;
        let first_line = "x".repeat(inner_width);
        let content = format!("{first_line}\nsecond\n");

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

        let backend = TestBackend::new(area_width, 10);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                render_editor_pair(frame, area, &session, " Current ", " Target ", None);
            })
            .unwrap();
        let buffer = terminal.backend().buffer().clone();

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

        // At this exact-fit boundary the cursor sits one column past the visible window
        // (see the S1 horizontal-scroll fix below), so h_off == 1 here. The shared scroll
        // shifts every row uniformly, including "second", which loses its leading "s".
        let h_off = inner_width.saturating_sub(inner_width) + 1;
        let expected_second = &"second"[h_off.min("second".len())..];

        let half_width = area_width / 2;
        let current_second_row = row_containing(0, half_width, expected_second)
            .unwrap_or_else(|| panic!("{expected_second:?} not found in Current panel"));
        let target_second_row = row_containing(half_width, area_width, expected_second)
            .unwrap_or_else(|| panic!("{expected_second:?} not found in Target panel"));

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
        use ratatui::{Terminal, backend::TestBackend};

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
            .build();
        let session = GameSession::new(scenario).unwrap();

        // "A" (append at end of line) puts the cursor past-EOL, beyond the inner width.
        let session = match session.record_action("A").unwrap() {
            SessionAfterAction::StillActive(session) => session,
            SessionAfterAction::Completed(_) => panic!("expected session to remain active"),
        };
        let cursor_col = inner_width + 8;
        assert_eq!(session.all_cursors(), vec![Pos::new(0, cursor_col)]);

        let backend = TestBackend::new(area_width, 10);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                render_editor_pair(frame, area, &session, " Current ", " Target ", None);
            })
            .unwrap();
        let buffer = terminal.backend().buffer().clone();

        // Rows must still stay in sync between the two panels even though the first line
        // overruns the panel width - no wrap means row count is unaffected by scrolling.
        // The shared h_off shifts the second line too, so search for its visible remainder
        // rather than the full marker text.
        let h_off = cursor_col - inner_width + 1;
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

        // The past-EOL cursor block must actually be rendered on screen: with h_off =
        // cursor_col - inner_width + 1, its local column inside the panel is
        // cursor_col - h_off = inner_width - 1, the last visible column.
        let local_col = cursor_col - h_off;
        assert_eq!(local_col, inner_width - 1);
        let cursor_x = 1 + u16::try_from(local_col).expect("column fits in u16"); // +1 for the left border
        let cursor_y = 1u16; // row 0 is the top border, row 1 is the first content line
        assert_eq!(
            buffer[(cursor_x, cursor_y)].symbol(),
            "\u{2588}",
            "past-EOL cursor block not visible at expected column {cursor_x} - \
             horizontal scroll did not bring it into view"
        );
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
        use ratatui::{Terminal, backend::TestBackend};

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
            .build();
        let session = crate::game::GameSession::new(scenario).unwrap();

        let backend = TestBackend::new(area_width, area_height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                render_editor_pair(frame, area, &session, " Current ", " Target ", None);
            })
            .unwrap();
        terminal.backend().buffer().clone()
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
        // area_height 12 -> panel_inner_height 10, half-height 5. Cursor at row 25 of 30 is
        // far past the first screen, and clamped against the document's last page: v_off =
        // min(25 - 5, 30 - 10) = 20, so line20 must be the exact top visible line (line19
        // just above it must have scrolled out) with the cursor's line25 visible below it.
        let area_width = 60u16;
        let area_height = 12u16;
        let buffer = render_tall_document_buffer(30, 25, area_width, area_height);
        let half_width = area_width / 2;

        assert!(
            !line_visible(&buffer, 0, half_width, "line19"),
            "line19 must have scrolled out of view"
        );
        assert!(
            line_visible(&buffer, 0, half_width, "line20"),
            "line20 must be the exact top visible line (v_off == 20)"
        );
        assert!(
            line_visible(&buffer, 0, half_width, "line25"),
            "cursor's line (line25) must be visible after scrolling"
        );
        assert!(
            line_visible(&buffer, half_width, area_width, "line20"),
            "Target panel must scroll in sync with Current"
        );
    }

    #[test]
    fn test_render_editor_pair_cursor_at_last_line_does_not_overscroll() {
        // area_height 12 -> panel_inner_height 10, half-height 5. Cursor on the last line
        // (row 14 of 15) must not push the offset past the document's end: v_off =
        // min(14 - 5, 15 - 10) = 5, so line5 is the exact top visible line (line4 just above
        // it must have scrolled out) and the last line lands within the pane.
        let area_width = 60u16;
        let area_height = 12u16;
        let buffer = render_tall_document_buffer(15, 14, area_width, area_height);
        let half_width = area_width / 2;

        assert!(
            line_visible(&buffer, 0, half_width, "line14"),
            "last line must be visible when the cursor sits on it"
        );
        assert!(
            line_visible(&buffer, 0, half_width, "line5"),
            "line5 must be the exact top visible line (v_off == 5)"
        );
        assert!(
            !line_visible(&buffer, 0, half_width, "line4"),
            "scroll must not run past the point needed to reveal the last line"
        );
    }

    #[test]
    fn test_render_editor_pair_cursor_within_first_screen_has_no_offset() {
        // Cursor sits within the first visible screen (row 3 <= inner_height/2 == 5), so no
        // vertical scroll should occur and line0 must remain visible at the top.
        let buffer = render_tall_document_buffer(30, 3, 60, 12);
        let half_width = 60 / 2;
        assert!(line_visible(&buffer, 0, half_width, "line0"));
        assert!(line_visible(&buffer, half_width, 60, "line0"));
    }

    #[test]
    fn test_render_editor_pair_vertical_scroll_boundary_stays_at_zero() {
        // inner_height 10, half-height 5: row == half-height is the last row that must NOT
        // trigger any scroll (v_off = row.saturating_sub(5) == 0).
        let buffer = render_tall_document_buffer(30, 5, 60, 12);
        let half_width = 60 / 2;
        assert!(line_visible(&buffer, 0, half_width, "line0"));
    }

    #[test]
    fn test_render_editor_pair_vertical_scroll_boundary_flips_to_one() {
        // inner_height 10, half-height 5: row == half-height + 1 is the first row that must
        // trigger a one-line scroll (v_off = row.saturating_sub(5) == 1), so the visible
        // window is exactly rows [1, 10] - line0 scrolled out, line11 not yet in view. "line10"
        // (not "line1") pins the top edge unambiguously: "line1" is also a substring of
        // "line10"/"line11", so it wouldn't distinguish v_off == 1 from v_off == 2.
        let buffer = render_tall_document_buffer(30, 6, 60, 12);
        let half_width = 60 / 2;
        assert!(
            !line_visible(&buffer, 0, half_width, "line0"),
            "line0 must have scrolled out of view at the v_off == 1 boundary"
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
