//! The pure parts of mouse handling: where the pointer is, what is under it,
//! how many times it clicked and how far the wheel turned.
//!
//! Nothing here touches the window, so every rule can be tested directly.

use std::time::{Duration, Instant};

use myterm_core::layout::{Axis, Divider, PaneId, Rect};
use myterm_core::Granularity;
use winit::event::MouseScrollDelta;

use crate::chrome;

/// Lines the history moves for one notch of a wheel.
pub const LINES_PER_NOTCH: f32 = 3.0;

/// Longest gap between clicks that still counts as a double or triple click.
const MULTI_CLICK: Duration = Duration::from_millis(400);

/// The cell under a pixel position, or `None` when it is outside the window.
pub fn cell_at(x: f64, y: f64, cell: (f32, f32), size: (u16, u16)) -> Option<(u16, u16)> {
    if x < 0.0 || y < 0.0 || cell.0 <= 0.0 || cell.1 <= 0.0 {
        return None;
    }
    let col = (x / f64::from(cell.0)) as u32;
    let row = (y / f64::from(cell.1)) as u32;
    (col < u32::from(size.0) && row < u32::from(size.1)).then_some((col as u16, row as u16))
}

/// Like [`cell_at`], but a pointer outside the window counts as the nearest
/// edge cell. Used while dragging, when the pointer can leave the window.
pub fn clamped_cell(x: f64, y: f64, cell: (f32, f32), size: (u16, u16)) -> (u16, u16) {
    if cell.0 <= 0.0 || cell.1 <= 0.0 {
        return (0, 0);
    }
    let col = (x.max(0.0) / f64::from(cell.0)) as u32;
    let row = (y.max(0.0) / f64::from(cell.1)) as u32;
    (
        col.min(u32::from(size.0.saturating_sub(1))) as u16,
        row.min(u32::from(size.1.saturating_sub(1))) as u16,
    )
}

/// What is under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    /// The close button of a tab.
    TabClose(usize),
    /// A divider between panes, with its place and the axis it splits.
    Divider(Rect, Axis),
    /// The header strip along the top of a pane: where it is picked up.
    PaneHeader(PaneId, Rect),
    /// The close button at the right end of a pane's header.
    PaneClose(PaneId),
    Pane(PaneId, Rect),
    Nothing,
}

fn inside(rect: Rect, col: u16, row: u16) -> bool {
    col >= rect.col
        && row >= rect.row
        && u32::from(col) < u32::from(rect.col) + u32::from(rect.cols)
        && u32::from(row) < u32::from(rect.row) + u32::from(rect.rows)
}

/// Find what is at `cell`. `tab_spans` is `Some` only while the tab bar shows.
pub fn hit(
    cell: (u16, u16),
    tab_spans: Option<&[(usize, usize, usize)]>,
    panes: &[(PaneId, Rect)],
    dividers: &[Divider],
) -> Hit {
    let (col, row) = cell;
    if let Some(spans) = tab_spans {
        if row < chrome::BAR_ROWS {
            if let Some(index) = chrome::close_at(spans, usize::from(col)) {
                return Hit::TabClose(index);
            }
            return chrome::tab_at(spans, usize::from(col)).map_or(Hit::Nothing, Hit::Tab);
        }
    }
    if let Some(d) = dividers.iter().find(|d| inside(d.rect, col, row)) {
        return Hit::Divider(d.rect, d.axis);
    }
    let Some((pane, rect)) = panes.iter().find(|(_, rect)| inside(*rect, col, row)) else {
        return Hit::Nothing;
    };
    if row < rect.row + HEADER_ROWS {
        return if chrome::header_close_at(*rect, col) {
            Hit::PaneClose(*pane)
        } else {
            Hit::PaneHeader(*pane, *rect)
        };
    }
    Hit::Pane(*pane, *rect)
}

/// Columns of margin inside a pane, on each side of its text.
pub const INSET_COLS: u16 = 1;
/// Rows of the header along the top of every pane.
pub const HEADER_ROWS: u16 = 2;
/// Rows of margin above and below a pane's text, in cell heights.
pub const INSET_ROWS: f32 = 0.5;

/// The size in cells of the terminal that lives in a pane `rect`: what is left
/// after the margin.
pub fn inner_size(rect: Rect) -> (u16, u16) {
    let cols = rect.cols.saturating_sub(2 * INSET_COLS).max(1);
    let rows = rect
        .rows
        .saturating_sub(HEADER_ROWS + (2.0 * INSET_ROWS) as u16)
        .max(1);
    (cols, rows)
}

/// Where the text of a pane `rect` starts, in pixels, as `(left, top)`.
pub fn text_origin(rect: Rect, cell: (f32, f32)) -> (f64, f64) {
    (
        (f64::from(rect.col) + f64::from(INSET_COLS)) * f64::from(cell.0),
        (f64::from(rect.row) + f64::from(HEADER_ROWS) + f64::from(INSET_ROWS)) * f64::from(cell.1),
    )
}

/// The text cell of pane `rect` under the pixel `pos`, counted from the
/// text's corner. A position outside the text counts as the nearest cell.
/// Used while dragging, when the pointer may leave the pane.
pub fn local(rect: Rect, pos: (f64, f64), cell: (f32, f32)) -> (usize, usize) {
    if cell.0 <= 0.0 || cell.1 <= 0.0 {
        return (0, 0);
    }
    let (cols, rows) = inner_size(rect);
    let (left, top) = text_origin(rect, cell);
    let col = ((pos.0 - left) / f64::from(cell.0)).floor().max(0.0) as usize;
    let row = ((pos.1 - top) / f64::from(cell.1)).floor().max(0.0) as usize;
    (
        col.min(usize::from(cols) - 1),
        row.min(usize::from(rows) - 1),
    )
}

/// Most lines a selection drag scrolls per step.
const MAX_EDGE_LINES: i32 = 10;

/// How far to scroll while a drag holds the pointer at height `y` (pixels) with
/// a pane `rect` of `cell_height`-pixel rows: positive towards older output when
/// it is above the pane, negative when below, 0 while inside. The further out,
/// the faster.
pub fn edge_lines(y: f64, rect: Rect, cell_height: f32) -> i32 {
    if cell_height <= 0.0 {
        return 0;
    }
    let height = f64::from(cell_height);
    let top = (f64::from(rect.row) + f64::from(HEADER_ROWS) + f64::from(INSET_ROWS)) * height;
    let bottom = top + f64::from(inner_size(rect).1) * height;
    if y < top {
        (((top - y) / height).ceil() as i32).clamp(1, MAX_EDGE_LINES)
    } else if y >= bottom {
        -((((y - bottom) / height).floor() as i32) + 1).clamp(1, MAX_EDGE_LINES)
    } else {
        0
    }
}

/// Most arrow presses one turn of the wheel sends to a full-screen program.
const MAX_WHEEL_ARROWS: u32 = 30;

/// The arrow keys the wheel sends on the alternate screen when the program did
/// not ask for the mouse: Up for positive `lines` (towards older output), Down
/// otherwise, in the form the program's cursor key mode expects.
pub fn wheel_arrows(lines: i32, app_cursor: bool) -> Vec<u8> {
    let key: &[u8] = match (lines > 0, app_cursor) {
        (true, false) => b"\x1b[A",
        (false, false) => b"\x1b[B",
        (true, true) => b"\x1bOA",
        (false, true) => b"\x1bOB",
    };
    key.repeat(lines.unsigned_abs().min(MAX_WHEEL_ARROWS) as usize)
}

/// Counts quick clicks on the same cell: one, two (word), three (line).
#[derive(Debug, Default)]
pub struct Clicks {
    last: Option<(Instant, (u16, u16))>,
    count: u8,
}

impl Clicks {
    /// Register a press and say how many clicks in a row it makes (1 to 3).
    pub fn press(&mut self, now: Instant, at: (u16, u16)) -> u8 {
        let repeated = self
            .last
            .is_some_and(|(then, cell)| cell == at && now.duration_since(then) <= MULTI_CLICK);
        self.count = if repeated && self.count < 3 {
            self.count + 1
        } else {
            1
        };
        self.last = Some((now, at));
        self.count
    }
}

/// How far a click count selects.
pub fn granularity(clicks: u8) -> Granularity {
    match clicks {
        2 => Granularity::Word,
        3.. => Granularity::Line,
        _ => Granularity::Cell,
    }
}

/// Turns wheel and touchpad movement into whole lines. Smooth scrolling
/// reports small pixel steps, so the remainder is kept for the next event.
#[derive(Debug, Default)]
pub struct Wheel {
    pending: f32,
}

impl Wheel {
    /// Lines to move: positive goes towards older output.
    pub fn lines(&mut self, delta: MouseScrollDelta, cell_height: f32) -> i32 {
        let amount = match delta {
            MouseScrollDelta::LineDelta(_, y) => y * LINES_PER_NOTCH,
            MouseScrollDelta::PixelDelta(position) => {
                if cell_height <= 0.0 {
                    return 0;
                }
                position.y as f32 / cell_height
            }
        };
        self.pending += amount;
        let whole = self.pending.trunc();
        self.pending -= whole;
        whole as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::PhysicalPosition;

    const CELL: (f32, f32) = (10.0, 20.0);

    #[test]
    fn a_drag_past_the_pane_edge_scrolls_faster_the_further_out() {
        // Rows 2..12 of the window, less the two header rows and half a row of
        // margin on each side: the text spans pixels 90..230.
        let pane = rect(0, 2, 10, 10);
        assert_eq!(edge_lines(100.0, pane, 20.0), 0, "inside");
        assert_eq!(edge_lines(90.0, pane, 20.0), 0, "the first row");
        assert_eq!(edge_lines(229.0, pane, 20.0), 0, "the last row");
        assert_eq!(edge_lines(89.0, pane, 20.0), 1, "just above: older output");
        assert_eq!(edge_lines(50.0, pane, 20.0), 2);
        assert_eq!(
            edge_lines(230.0, pane, 20.0),
            -1,
            "just below: newer output"
        );
        assert_eq!(edge_lines(280.0, pane, 20.0), -3);
        assert_eq!(edge_lines(-9000.0, pane, 20.0), 10, "capped");
        assert_eq!(edge_lines(9000.0, pane, 20.0), -10, "capped");
    }

    fn rect(col: u16, row: u16, cols: u16, rows: u16) -> Rect {
        Rect {
            col,
            row,
            cols,
            rows,
        }
    }

    #[test]
    fn pixels_map_to_cells_and_outside_is_none() {
        assert_eq!(cell_at(0.0, 0.0, CELL, (80, 24)), Some((0, 0)));
        assert_eq!(cell_at(19.9, 39.9, CELL, (80, 24)), Some((1, 1)));
        assert_eq!(cell_at(799.0, 479.0, CELL, (80, 24)), Some((79, 23)));
        assert_eq!(cell_at(800.0, 0.0, CELL, (80, 24)), None);
        assert_eq!(cell_at(0.0, 480.0, CELL, (80, 24)), None);
        assert_eq!(cell_at(-1.0, 5.0, CELL, (80, 24)), None);
        assert_eq!(cell_at(5.0, 5.0, (0.0, 0.0), (80, 24)), None);
    }

    #[test]
    fn dragging_outside_the_window_sticks_to_the_edge() {
        assert_eq!(clamped_cell(-50.0, -5.0, CELL, (80, 24)), (0, 0));
        assert_eq!(clamped_cell(5000.0, 5000.0, CELL, (80, 24)), (79, 23));
        assert_eq!(clamped_cell(25.0, 45.0, CELL, (80, 24)), (2, 2));
    }

    #[test]
    fn hits_find_tabs_dividers_and_panes() {
        // The tab bar is two rows tall, so the panes start on row 2.
        let panes = [(1, rect(0, 2, 40, 22)), (2, rect(41, 2, 39, 22))];
        let dividers = [Divider {
            axis: Axis::SideBySide,
            rect: rect(40, 2, 1, 22),
        }];
        let spans = [(0usize, 0usize, 8usize), (1, 8, 8)];
        let at = |c, r| hit((c, r), Some(&spans), &panes, &dividers);
        let full = chrome::tab_spans(120, &["a".to_string()], 0);
        let (_, start, width) = full[1];
        assert_eq!(
            hit(
                ((start + width - 2) as u16, 1),
                Some(&full),
                &panes,
                &dividers
            ),
            Hit::TabClose(0)
        );
        assert_eq!(at(3, 0), Hit::Tab(0));
        assert_eq!(
            at(3, 1),
            Hit::Tab(0),
            "the second bar row is part of the tab"
        );
        assert_eq!(at(9, 1), Hit::Tab(1));
        assert_eq!(at(30, 0), Hit::Nothing, "empty part of the bar");
        assert_eq!(
            at(40, 5),
            Hit::Divider(rect(40, 2, 1, 22), Axis::SideBySide)
        );
        assert_eq!(at(10, 5), Hit::Pane(1, rect(0, 2, 40, 22)));
        assert_eq!(at(41, 4), Hit::Pane(2, rect(41, 2, 39, 22)));
        // The first rows of a pane are its header; the last three columns of it
        // are the close button.
        assert_eq!(at(10, 2), Hit::PaneHeader(1, rect(0, 2, 40, 22)));
        assert_eq!(at(41, 2), Hit::PaneHeader(2, rect(41, 2, 39, 22)));
        assert_eq!(at(37, 2), Hit::PaneClose(1));
        assert_eq!(at(39, 2), Hit::PaneClose(1));
        assert_eq!(at(36, 2), Hit::PaneHeader(1, rect(0, 2, 40, 22)));
        assert_eq!(at(79, 2), Hit::PaneClose(2));
        assert_eq!(
            at(10, 3),
            Hit::PaneHeader(1, rect(0, 2, 40, 22)),
            "the header is two rows"
        );
        assert_eq!(at(37, 3), Hit::PaneClose(1));
        assert_eq!(at(10, 4), Hit::Pane(1, rect(0, 2, 40, 22)));
        // Without a tab bar, row 0 is the header of the panes.
        let panes = [(1, rect(0, 0, 80, 24))];
        assert_eq!(
            hit((5, 0), None, &panes, &[]),
            Hit::PaneHeader(1, rect(0, 0, 80, 24))
        );
    }

    #[test]
    fn local_cells_are_clamped_into_the_pane() {
        // Text starts one column (10 px) inside, below the two header rows and half a
        // row (10 px) of margin.
        let r = rect(41, 1, 39, 23);
        let at = |x, y| local(r, (x, y), CELL);
        assert_eq!(at(420.0 + 45.0, 60.0 + 10.0 + 3.0 * 20.0 + 5.0), (4, 3));
        assert_eq!(at(0.0, 0.0), (0, 0));
        assert_eq!(at(9000.0, 9000.0), (36, 19));
    }

    #[test]
    fn a_pane_keeps_a_margin_inside_its_cells() {
        assert_eq!(inner_size(rect(0, 2, 80, 22)), (78, 19));
        assert_eq!(inner_size(rect(0, 0, 2, 1)), (1, 1), "never empty");
    }

    #[test]
    fn quick_clicks_on_one_cell_count_up_to_three() {
        let mut clicks = Clicks::default();
        let t = Instant::now();
        let at = (4, 4);
        assert_eq!(clicks.press(t, at), 1);
        assert_eq!(clicks.press(t + Duration::from_millis(100), at), 2);
        assert_eq!(clicks.press(t + Duration::from_millis(200), at), 3);
        // A fourth quick click starts over.
        assert_eq!(clicks.press(t + Duration::from_millis(300), at), 1);
    }

    #[test]
    fn a_slow_click_or_another_cell_starts_over() {
        let mut clicks = Clicks::default();
        let t = Instant::now();
        assert_eq!(clicks.press(t, (1, 1)), 1);
        assert_eq!(clicks.press(t + Duration::from_millis(100), (2, 1)), 1);
        assert_eq!(clicks.press(t + Duration::from_millis(200), (2, 1)), 2);
        assert_eq!(clicks.press(t + Duration::from_secs(2), (2, 1)), 1);
    }

    #[test]
    fn clicks_choose_how_far_a_selection_snaps() {
        assert_eq!(granularity(1), Granularity::Cell);
        assert_eq!(granularity(2), Granularity::Word);
        assert_eq!(granularity(3), Granularity::Line);
    }

    #[test]
    fn a_wheel_notch_is_three_lines_and_up_goes_back() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.lines(MouseScrollDelta::LineDelta(0.0, 1.0), 20.0), 3);
        assert_eq!(
            wheel.lines(MouseScrollDelta::LineDelta(0.0, -2.0), 20.0),
            -6
        );
    }

    #[test]
    fn smooth_scrolling_keeps_the_remainder() {
        let mut wheel = Wheel::default();
        let step = |y: f64| MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, y));
        // 7 px of a 20 px line: nothing yet, then a whole line, with 4 left over.
        assert_eq!(wheel.lines(step(7.0), 20.0), 0);
        assert_eq!(wheel.lines(step(17.0), 20.0), 1);
        assert_eq!(wheel.lines(step(16.0), 20.0), 1);
        assert_eq!(wheel.lines(step(0.0), 0.0), 0);
    }

    #[test]
    fn the_wheel_becomes_arrow_keys_in_the_form_the_program_expects() {
        assert_eq!(wheel_arrows(2, false), b"\x1b[A\x1b[A");
        assert_eq!(wheel_arrows(-1, false), b"\x1b[B");
        assert_eq!(wheel_arrows(3, true), b"\x1bOA\x1bOA\x1bOA");
        assert_eq!(wheel_arrows(-2, true), b"\x1bOB\x1bOB");
        assert!(wheel_arrows(0, false).is_empty());
        // A huge flick does not flood the program.
        assert_eq!(wheel_arrows(1000, false).len(), 3 * 30);
    }
}
