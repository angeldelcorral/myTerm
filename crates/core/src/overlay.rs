//! Drawing helpers shared by the text overlays (shell picker, setup menu).

use crate::cell::{Attrs, Color};
use crate::grid::Grid;

/// Accent color used for titles and the highlighted row.
pub(crate) const ACCENT: Color = Color::Rgb(0x89, 0xb4, 0xfa);

pub(crate) fn title_attrs() -> Attrs {
    Attrs {
        fg: ACCENT,
        bold: true,
        ..Attrs::default()
    }
}

pub(crate) fn dim_attrs() -> Attrs {
    Attrs {
        dim: true,
        ..Attrs::default()
    }
}

/// Write `text` on `row`, clipped to the grid width.
pub(crate) fn write_line(grid: &mut Grid, row: usize, text: &str, attrs: Attrs) {
    if row >= grid.rows() {
        return;
    }
    grid.set_cursor(row + 1, 1);
    let previous = grid.attrs;
    grid.attrs = attrs;
    for ch in text.chars().take(grid.cols()) {
        grid.put_char(ch);
    }
    grid.attrs = previous;
}

/// Write `text` starting at `row`, wrapping at the grid width.
///
/// Returns the first row after the text. Nothing is drawn past the last row.
pub(crate) fn write_wrapped(grid: &mut Grid, row: usize, text: &str, attrs: Attrs) -> usize {
    let width = grid.cols().max(1);
    let chars: Vec<char> = text.chars().collect();
    let mut next = row;
    for chunk in chars.chunks(width) {
        let line: String = chunk.iter().collect();
        write_line(grid, next, &line, attrs);
        next += 1;
    }
    next.max(row + 1)
}
