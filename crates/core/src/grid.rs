//! The screen grid: character cells, cursor movement and scrollback.

use std::collections::VecDeque;

use crate::cell::{Attrs, Cell};

/// The main screen, kept aside while a program shows the alternate one.
#[derive(Debug, Clone)]
struct MainScreen {
    screen: Vec<Vec<Cell>>,
    region_top: usize,
    region_bottom: usize,
}

/// A terminal screen grid with a bounded scrollback buffer.
#[derive(Debug, Clone)]
pub struct Grid {
    cols: usize,
    rows: usize,
    scrollback_capacity: usize,
    scrollback: VecDeque<Vec<Cell>>,
    /// Absolute number of the oldest line kept in `scrollback`. Every line has a
    /// number that never changes while it exists: scrollback index `i` is
    /// `base_line + i`, and screen row `r` is `base_line + scrollback.len() + r`.
    base_line: u64,
    screen: Vec<Vec<Cell>>,
    cursor_row: usize,
    cursor_col: usize,
    /// Current SGR attributes applied to printed characters.
    pub attrs: Attrs,
    saved_cursor: (usize, usize, Attrs),
    /// Scroll region: first and last row (inclusive) that scroll. The whole
    /// screen unless a program set margins with `CSI t ; b r`.
    region_top: usize,
    region_bottom: usize,
    /// Set while the alternate screen is shown: the main screen waiting to come back.
    alt: Option<MainScreen>,
}

impl Grid {
    /// Create a new grid. `cols` and `rows` are clamped to at least 1.
    pub fn new(cols: usize, rows: usize, scrollback: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let screen = (0..rows).map(|_| vec![Cell::default(); cols]).collect();
        Self {
            cols,
            rows,
            scrollback_capacity: scrollback,
            scrollback: VecDeque::new(),
            base_line: 0,
            screen,
            cursor_row: 0,
            cursor_col: 0,
            attrs: Attrs::default(),
            saved_cursor: (0, 0, Attrs::default()),
            region_top: 0,
            region_bottom: rows - 1,
            alt: None,
        }
    }

    fn blank_line_with(&self, cols: usize) -> Vec<Cell> {
        vec![Cell::default(); cols]
    }

    fn blank_line(&self) -> Vec<Cell> {
        self.blank_line_with(self.cols)
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Cursor position as (row, col), clamped to the visible screen.
    pub fn cursor(&self) -> (usize, usize) {
        (
            self.cursor_row,
            self.cursor_col.min(self.cols.saturating_sub(1)),
        )
    }

    pub fn cursor_row(&self) -> usize {
        self.cursor_row
    }

    pub fn cursor_col(&self) -> usize {
        self.cursor_col
    }

    /// The visible screen lines, top to bottom.
    pub fn screen(&self) -> &[Vec<Cell>] {
        &self.screen
    }

    /// A cell on the visible screen. Returns a blank cell when out of bounds.
    pub fn cell(&self, row: usize, col: usize) -> Cell {
        self.screen
            .get(row)
            .and_then(|line| line.get(col))
            .copied()
            .unwrap_or_default()
    }

    /// Copy of the visible screen, cursor and attributes without the
    /// scrollback.
    ///
    /// Rendering only needs what is on screen, and cloning a full scrollback
    /// (10,000 lines by default) on every frame cost over 10 ms.
    pub fn clone_visible(&self) -> Grid {
        Grid {
            cols: self.cols,
            rows: self.rows,
            scrollback_capacity: self.scrollback_capacity,
            scrollback: VecDeque::new(),
            base_line: self.base_line + self.scrollback.len() as u64,
            screen: self.screen.clone(),
            cursor_row: self.cursor_row,
            cursor_col: self.cursor_col,
            attrs: self.attrs,
            saved_cursor: self.saved_cursor,
            region_top: self.region_top,
            region_bottom: self.region_bottom,
            alt: None,
        }
    }

    /// Absolute number of the oldest line still kept (see `abs_row`).
    pub fn base_line(&self) -> u64 {
        self.base_line
    }

    /// Absolute number of screen row `row`; it stays the same while the line
    /// scrolls into the history.
    pub fn abs_row(&self, row: usize) -> u64 {
        self.base_line + self.scrollback.len() as u64 + row as u64
    }

    /// The line with this absolute number, if it still exists.
    pub fn line_at(&self, abs: u64) -> Option<&[Cell]> {
        let index = abs.checked_sub(self.base_line)? as usize;
        let history = self.scrollback.len();
        if index < history {
            Some(&self.scrollback[index])
        } else {
            self.screen.get(index - history).map(Vec::as_slice)
        }
    }

    /// What is on screen when scrolled `offset` lines back into the history
    /// (clamped to what exists), and where the cursor is in it, if it shows.
    /// Like [`Grid::clone_visible`] it does not copy the whole history.
    pub fn view(&self, offset: usize) -> (Grid, Option<(usize, usize)>) {
        let history = self.scrollback.len();
        // The alternate screen has no history to scroll back into.
        let offset = if self.alt.is_some() {
            0
        } else {
            offset.min(history)
        };
        let start = history - offset;
        let screen: Vec<Vec<Cell>> = (start..start + self.rows)
            .map(|i| {
                if i < history {
                    self.scrollback[i].clone()
                } else {
                    self.screen[i - history].clone()
                }
            })
            .collect();
        let cursor_row = self.cursor_row + offset;
        let cursor = (cursor_row < self.rows).then_some((cursor_row, self.cursor_col));
        let grid = Grid {
            cols: self.cols,
            rows: self.rows,
            scrollback_capacity: self.scrollback_capacity,
            scrollback: VecDeque::new(),
            // Row `r` of the view is the line numbered `abs_row(r) - offset`.
            base_line: self.base_line + (history - offset) as u64,
            screen,
            cursor_row: cursor_row.min(self.rows - 1),
            cursor_col: self.cursor_col,
            attrs: self.attrs,
            saved_cursor: self.saved_cursor,
            region_top: self.region_top,
            region_bottom: self.region_bottom,
            alt: None,
        };
        (grid, cursor)
    }

    fn push_scrollback(&mut self, line: Vec<Cell>) {
        if self.scrollback_capacity == 0 {
            self.base_line += 1;
            return;
        }
        self.scrollback.push_back(line);
        while self.scrollback.len() > self.scrollback_capacity {
            self.scrollback.pop_front();
            self.base_line += 1;
        }
    }

    fn clear_scrollback(&mut self) {
        self.base_line += self.scrollback.len() as u64;
        self.scrollback.clear();
    }

    /// Mark the cells of `row` from column `from` to `to` (inclusive) as
    /// selected, used to draw a selection.
    pub fn select_cells(&mut self, row: usize, from: usize, to: usize) {
        if let Some(line) = self.screen.get_mut(row) {
            for cell in line.iter_mut().take(to + 1).skip(from) {
                cell.attrs.selected = true;
            }
        }
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    pub fn scrollback(&self) -> &VecDeque<Vec<Cell>> {
        &self.scrollback
    }

    // ---- printing ----

    /// Print a character at the cursor, wrapping to the next line if needed.
    pub fn put_char(&mut self, ch: char) {
        if self.cursor_col >= self.cols {
            // The text reached the edge: this line goes on in the next one.
            let row = self.cursor_row.min(self.rows - 1);
            if let Some(last) = self.screen[row].last_mut() {
                last.wrap = true;
            }
            self.newline();
        }
        if self.cursor_row >= self.rows {
            self.cursor_row = self.rows - 1;
        }
        self.screen[self.cursor_row][self.cursor_col] = Cell::new(ch, self.attrs);
        self.cursor_col += 1;
    }

    // ---- cursor / line movement ----

    pub fn carriage_return(&mut self) {
        self.cursor_col = 0;
    }

    /// Move down one line, scrolling if at the bottom. Keeps the column.
    pub fn line_feed(&mut self) {
        if self.cursor_row == self.region_bottom {
            self.scroll_up(1);
        } else if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        }
    }

    /// Carriage return plus line feed (used for wrapping).
    pub fn newline(&mut self) {
        self.cursor_col = 0;
        self.line_feed();
    }

    pub fn reverse_index(&mut self) {
        if self.cursor_row == self.region_top {
            self.scroll_down(1);
        } else if self.cursor_row > 0 {
            self.cursor_row -= 1;
        }
    }

    pub fn backspace(&mut self) {
        self.cursor_col = self.cursor_col.saturating_sub(1);
    }

    pub fn tab(&mut self) {
        let next = ((self.cursor_col / 8) + 1) * 8;
        self.cursor_col = next.min(self.cols.saturating_sub(1));
    }

    pub fn move_up(&mut self, n: usize) {
        self.cursor_row = self.cursor_row.saturating_sub(n);
    }

    pub fn move_down(&mut self, n: usize) {
        self.cursor_row = (self.cursor_row + n).min(self.rows - 1);
    }

    pub fn move_left(&mut self, n: usize) {
        self.cursor_col = self.cursor_col.saturating_sub(n);
    }

    pub fn move_right(&mut self, n: usize) {
        self.cursor_col = (self.cursor_col + n).min(self.cols.saturating_sub(1));
    }

    /// Set cursor from 1-based row/column coordinates.
    pub fn set_cursor(&mut self, row1: usize, col1: usize) {
        self.cursor_row = row1.saturating_sub(1).min(self.rows - 1);
        self.cursor_col = col1.saturating_sub(1).min(self.cols - 1);
    }

    pub fn set_cursor_row(&mut self, row1: usize) {
        self.cursor_row = row1.saturating_sub(1).min(self.rows - 1);
    }

    pub fn set_cursor_col(&mut self, col1: usize) {
        self.cursor_col = col1.saturating_sub(1).min(self.cols - 1);
    }

    pub fn save_cursor(&mut self) {
        self.saved_cursor = (self.cursor_row, self.cursor_col, self.attrs);
    }

    pub fn restore_cursor(&mut self) {
        let (row, col, attrs) = self.saved_cursor;
        self.cursor_row = row.min(self.rows - 1);
        self.cursor_col = col.min(self.cols.saturating_sub(1));
        self.attrs = attrs;
    }

    // ---- scrolling ----

    /// True while the alternate screen is shown.
    pub fn is_alt(&self) -> bool {
        self.alt.is_some()
    }

    /// Show a blank alternate screen, keeping the main one (and its history)
    /// aside. Does nothing when it is already shown.
    pub fn enter_alt(&mut self) {
        if self.alt.is_some() {
            return;
        }
        let blank: Vec<Vec<Cell>> = (0..self.rows).map(|_| self.blank_line()).collect();
        let main = MainScreen {
            screen: std::mem::replace(&mut self.screen, blank),
            region_top: self.region_top,
            region_bottom: self.region_bottom,
        };
        self.alt = Some(main);
        self.reset_scroll_region();
    }

    /// Bring the main screen back. False when the alternate one was not shown.
    pub fn leave_alt(&mut self) -> bool {
        let Some(main) = self.alt.take() else {
            return false;
        };
        self.screen = main.screen;
        self.region_top = main.region_top;
        self.region_bottom = main.region_bottom;
        true
    }

    /// True when no margins are set, so the whole screen scrolls.
    fn region_is_full(&self) -> bool {
        self.region_top == 0 && self.region_bottom + 1 == self.rows
    }

    /// Set the scroll region from 1-based margins as `CSI t ; b r` gives them
    /// (0 means the default: the first and last row), and send the cursor home.
    /// Without margins the whole screen scrolls; margins that do not leave at
    /// least two rows are ignored, as xterm does.
    pub fn set_scroll_region(&mut self, top: usize, bottom: usize) {
        let first = top.max(1) - 1;
        let last = if bottom == 0 {
            self.rows
        } else {
            bottom.min(self.rows)
        } - 1;
        if top == 0 && bottom == 0 {
            self.reset_scroll_region();
        } else if first < last {
            self.region_top = first;
            self.region_bottom = last;
        } else {
            return;
        }
        self.cursor_row = 0;
        self.cursor_col = 0;
    }

    fn reset_scroll_region(&mut self) {
        self.region_top = 0;
        self.region_bottom = self.rows - 1;
    }

    /// Scroll the region up: its top line leaves and a blank one appears at
    /// the bottom. Only a full-screen scroll feeds the history.
    pub fn scroll_up(&mut self, n: usize) {
        let height = self.region_bottom - self.region_top + 1;
        let n = n.max(1).min(height);
        let full = self.region_is_full() && self.alt.is_none();
        for _ in 0..n {
            let line = self.screen.remove(self.region_top);
            if full {
                self.push_scrollback(line);
            }
            let blank = self.blank_line();
            self.screen.insert(self.region_bottom, blank);
        }
    }

    pub fn scroll_down(&mut self, n: usize) {
        let height = self.region_bottom - self.region_top + 1;
        let n = n.max(1).min(height);
        for _ in 0..n {
            self.screen.remove(self.region_bottom);
            let blank = self.blank_line();
            self.screen.insert(self.region_top, blank);
        }
    }

    // ---- erasing ----

    pub fn erase_in_display(&mut self, mode: u8) {
        match mode {
            0 => {
                for col in self.cursor_col..self.cols {
                    self.screen[self.cursor_row][col] = Cell::default();
                }
                for row in (self.cursor_row + 1)..self.rows {
                    self.screen[row] = self.blank_line();
                }
            }
            1 => {
                for col in 0..=self.cursor_col.min(self.cols - 1) {
                    self.screen[self.cursor_row][col] = Cell::default();
                }
                for row in 0..self.cursor_row {
                    self.screen[row] = self.blank_line();
                }
            }
            2 => {
                for row in 0..self.rows {
                    self.screen[row] = self.blank_line();
                }
            }
            3 => {
                self.clear_scrollback();
            }
            _ => {}
        }
    }

    pub fn erase_in_line(&mut self, mode: u8) {
        match mode {
            0 => {
                for col in self.cursor_col..self.cols {
                    self.screen[self.cursor_row][col] = Cell::default();
                }
            }
            1 => {
                for col in 0..=self.cursor_col.min(self.cols - 1) {
                    self.screen[self.cursor_row][col] = Cell::default();
                }
            }
            2 => {
                self.screen[self.cursor_row] = self.blank_line();
            }
            _ => {}
        }
    }

    pub fn erase_chars(&mut self, n: usize) {
        let end = (self.cursor_col + n).min(self.cols);
        for col in self.cursor_col..end {
            self.screen[self.cursor_row][col] = Cell::default();
        }
    }

    // ---- inserting / deleting ----

    pub fn insert_chars(&mut self, n: usize) {
        let row = self.cursor_row;
        let col = self.cursor_col;
        if col >= self.cols {
            return;
        }
        // The count comes straight from the program's output (up to u32::MAX);
        // anything beyond the cells to the right of the cursor falls off the edge.
        let n = n.min(self.cols - col);
        for _ in 0..n {
            self.screen[row].insert(col, Cell::default());
        }
        self.screen[row].truncate(self.cols);
    }

    pub fn delete_chars(&mut self, n: usize) {
        let row = self.cursor_row;
        let col = self.cursor_col;
        if col >= self.cols {
            return;
        }
        let end = (col + n).min(self.cols);
        self.screen[row].drain(col..end);
        while self.screen[row].len() < self.cols {
            self.screen[row].push(Cell::default());
        }
    }

    /// Insert blank lines at the cursor, pushing the ones below towards the end
    /// of the scroll region. Does nothing with the cursor outside the region.
    pub fn insert_lines(&mut self, n: usize) {
        if self.cursor_row < self.region_top || self.cursor_row > self.region_bottom {
            return;
        }
        let n = n.clamp(1, self.region_bottom - self.cursor_row + 1);
        for _ in 0..n {
            self.screen.remove(self.region_bottom);
            let blank = self.blank_line();
            self.screen.insert(self.cursor_row, blank);
        }
    }

    /// Delete lines at the cursor, pulling the ones below up and leaving blank
    /// lines at the end of the scroll region.
    pub fn delete_lines(&mut self, n: usize) {
        if self.cursor_row < self.region_top || self.cursor_row > self.region_bottom {
            return;
        }
        let n = n.clamp(1, self.region_bottom - self.cursor_row + 1);
        for _ in 0..n {
            self.screen.remove(self.cursor_row);
            let blank = self.blank_line();
            self.screen.insert(self.region_bottom, blank);
        }
    }

    // ---- reset / resize ----

    pub fn reset(&mut self) {
        self.alt = None;
        self.screen = (0..self.rows)
            .map(|_| self.blank_line_with(self.cols))
            .collect();
        self.clear_scrollback();
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.attrs = Attrs::default();
        self.saved_cursor = (0, 0, Attrs::default());
        self.reset_scroll_region();
    }

    /// Resize the screen being shown; `history` says whether lines that scroll
    /// off the top go to the scrollback (not on the alternate screen).
    fn resize_shown(&mut self, cols: usize, rows: usize, history: bool) {
        for line in self.screen.iter_mut() {
            line.resize(cols, Cell::default());
        }

        // Shrinking: blank lines below the cursor go first, so a prompt near the
        // top survives; only then do lines scroll off the top (the cursor
        // follows its line).
        let blank = vec![Cell::default(); cols];
        while self.screen.len() > rows {
            let last = self.screen.len() - 1;
            if last > self.cursor_row && self.screen[last] == blank {
                self.screen.pop();
                continue;
            }
            let line = self.screen.remove(0);
            self.cursor_row = self.cursor_row.saturating_sub(1);
            if history {
                self.push_scrollback(line);
            }
        }
        while self.screen.len() < rows {
            self.screen.push(self.blank_line_with(cols));
        }

        self.cols = cols;
        self.rows = rows;
        self.reset_scroll_region();
        self.cursor_row = self.cursor_row.min(rows - 1);
        self.cursor_col = self.cursor_col.min(cols - 1);
    }
    /// Replace the history with `lines`, keeping at most the capacity.
    fn set_scrollback(&mut self, lines: Vec<Vec<Cell>>) {
        self.scrollback = lines.into();
        while self.scrollback.len() > self.scrollback_capacity {
            self.scrollback.pop_front();
            self.base_line += 1;
        }
    }

    /// Resize to `cols` by `rows`. Lines that wrapped at the edge are joined and
    /// split again for the new width, so text comes back when the width does.
    /// The alternate screen, which programs redraw, is only cut or padded.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let rewrap = cols != self.cols;
        let Some(mut hidden) = self.alt.take() else {
            if rewrap {
                let history = std::mem::take(&mut self.scrollback).into();
                let screen = std::mem::take(&mut self.screen);
                let done = reflow(
                    history,
                    screen,
                    (self.cursor_row, self.cursor_col),
                    cols,
                    rows,
                );
                self.set_scrollback(done.scrollback);
                self.screen = done.screen;
                (self.cursor_row, self.cursor_col) = done.cursor;
            }
            self.resize_shown(cols, rows, true);
            return;
        };
        if rewrap {
            let history = std::mem::take(&mut self.scrollback).into();
            let screen = std::mem::take(&mut hidden.screen);
            let (row, col, _) = self.saved_cursor;
            let done = reflow(history, screen, (row, col), cols, rows);
            self.set_scrollback(done.scrollback);
            hidden.screen = done.screen;
            (self.saved_cursor.0, self.saved_cursor.1) = done.cursor;
        }
        // The main screen is out of sight: keep its bottom lines, send the rest
        // to the history, and let the alternate one resize without feeding it.
        for line in hidden.screen.iter_mut() {
            line.resize(cols, Cell::default());
        }
        // Same rules as a normal shrink: blank lines below the saved cursor go
        // first, then lines leave from the top and the cursor follows its line.
        let blank = vec![Cell::default(); cols];
        let mut cursor_row = self.saved_cursor.0;
        while hidden.screen.len() > rows {
            let last = hidden.screen.len() - 1;
            if last > cursor_row && hidden.screen[last] == blank {
                hidden.screen.pop();
                continue;
            }
            let line = hidden.screen.remove(0);
            cursor_row = cursor_row.saturating_sub(1);
            self.push_scrollback(line);
        }
        self.saved_cursor.0 = cursor_row;
        while hidden.screen.len() < rows {
            hidden.screen.push(vec![Cell::default(); cols]);
        }
        hidden.region_top = 0;
        hidden.region_bottom = rows - 1;
        self.alt = Some(hidden);
        self.resize_shown(cols, rows, false);
    }
}

/// The lines and cursor after [`reflow`].
struct Reflowed {
    scrollback: Vec<Vec<Cell>>,
    screen: Vec<Vec<Cell>>,
    cursor: (usize, usize),
}

/// Lay the history and the screen out again for `cols` columns and `rows`
/// rows. Consecutive lines joined by a wrap mark are one logical line, which is
/// split again at the new width. The screen keeps its place in the text; it only
/// moves down when what it holds no longer fits.
fn reflow(
    history: Vec<Vec<Cell>>,
    screen: Vec<Vec<Cell>>,
    cursor: (usize, usize),
    cols: usize,
    rows: usize,
) -> Reflowed {
    let screen_top = history.len();
    let cursor_line = screen_top + cursor.0.min(screen.len().saturating_sub(1));
    let lines: Vec<Vec<Cell>> = history.into_iter().chain(screen).collect();
    let mut out: Vec<Vec<Cell>> = Vec::with_capacity(lines.len());
    let (mut new_cursor, mut new_top) = ((0, 0), 0);
    let mut i = 0;
    while i < lines.len() {
        let first_out = out.len();
        let mut cells: Vec<Cell> = Vec::new();
        let (mut cursor_at, mut top_at) = (None, None);
        loop {
            if i == cursor_line {
                cursor_at = Some(cells.len() + cursor.1);
            }
            if i == screen_top {
                top_at = Some(cells.len());
            }
            let wraps = lines[i].last().is_some_and(|cell| cell.wrap);
            cells.extend_from_slice(&lines[i]);
            i += 1;
            if !wraps || i >= lines.len() {
                break;
            }
        }
        for cell in &mut cells {
            cell.wrap = false;
        }
        // Blank space after the text is not text, except up to the cursor.
        let keep = cursor_at.map_or(0, |at| at.min(cells.len()));
        while cells.len() > keep && cells.last().is_some_and(Cell::is_blank) {
            cells.pop();
        }
        // A cursor just past a full line waits at its edge (the pending wrap)
        // instead of opening a new row.
        let pending = |at: usize| at > 0 && at.is_multiple_of(cols) && at >= cells.len();
        let wanted = cursor_at.map_or(1, |at| at / cols + 1 - usize::from(pending(at)));
        let count = cells.len().div_ceil(cols).max(1).max(wanted);
        for part in 0..count {
            let from = (part * cols).min(cells.len());
            let to = (from + cols).min(cells.len());
            let mut line = cells[from..to].to_vec();
            line.resize(cols, Cell::default());
            if (part + 1) * cols < cells.len() {
                line[cols - 1].wrap = true;
            }
            out.push(line);
        }
        if let Some(at) = cursor_at {
            new_cursor = if pending(at) {
                (first_out + at / cols - 1, cols)
            } else {
                (first_out + at / cols, at % cols)
            };
        }
        if let Some(at) = top_at {
            new_top = first_out + at / cols;
        }
    }
    // The screen starts where it did, and moves down only to keep the cursor
    // and the last line with text in view.
    let last_text = out
        .iter()
        .rposition(|line| !line.iter().all(Cell::is_blank))
        .map_or(0, |index| index + 1);
    let end = last_text.max(new_cursor.0 + 1);
    let start = new_top.max(end.saturating_sub(rows));
    while out.len() < start + rows {
        out.push(vec![Cell::default(); cols]);
    }
    let mut screen = out.split_off(start);
    screen.truncate(rows);
    Reflowed {
        scrollback: out,
        screen,
        cursor: (new_cursor.0 - start, new_cursor.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(g: &mut Grid, text: &str) {
        for ch in text.chars() {
            if ch == '\n' {
                g.carriage_return();
                g.line_feed();
            } else {
                g.put_char(ch);
            }
        }
    }

    fn row_text(line: &[Cell]) -> String {
        line.iter()
            .map(|c| c.ch)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    fn rows_of(g: &Grid) -> Vec<String> {
        g.screen().iter().map(|l| row_text(l)).collect()
    }

    #[test]
    fn narrowing_wraps_a_line_and_widening_joins_it_back() {
        let mut g = Grid::new(10, 4, 100);
        write(&mut g, "abcdefghij\nxy");
        g.resize(5, 4);
        assert_eq!(rows_of(&g), ["abcde", "fghij", "xy", ""]);
        g.resize(10, 4);
        assert_eq!(rows_of(&g), ["abcdefghij", "xy", "", ""]);
    }

    #[test]
    fn text_cut_by_a_narrow_window_is_back_at_the_original_width() {
        let mut g = Grid::new(20, 3, 100);
        write(&mut g, "0123456789abcdefghij\nshort");
        g.resize(4, 3);
        g.resize(20, 3);
        assert_eq!(rows_of(&g), ["0123456789abcdefghij", "short", ""]);
    }

    #[test]
    fn the_cursor_stays_on_its_text_when_the_line_wraps() {
        let mut g = Grid::new(10, 4, 100);
        write(&mut g, "abcdefgh");
        assert_eq!(g.cursor(), (0, 8));
        g.resize(5, 4);
        assert_eq!(g.cursor(), (1, 3));
        g.resize(10, 4);
        assert_eq!(g.cursor(), (0, 8));
    }

    #[test]
    fn lines_that_did_not_wrap_stay_apart() {
        let mut g = Grid::new(4, 4, 100);
        write(&mut g, "ab\ncd");
        g.resize(10, 4);
        assert_eq!(rows_of(&g), ["ab", "cd", "", ""]);
    }

    #[test]
    fn the_history_is_laid_out_again_too() {
        let mut g = Grid::new(10, 2, 100);
        write(&mut g, "abcdefghij\nsecond\nthird");
        assert_eq!(g.scrollback_len(), 1);
        g.resize(5, 2);
        let history: Vec<String> = g.scrollback().iter().map(|l| row_text(l)).collect();
        assert_eq!(history, ["abcde", "fghij", "secon"]);
        assert_eq!(rows_of(&g), ["d", "third"]);
    }

    #[test]
    fn a_line_split_across_the_history_and_the_screen_joins_again() {
        let mut g = Grid::new(5, 2, 100);
        write(&mut g, "abcdefghij\nxy");
        // "abcde" is in the history, "fghij" and "xy" on the screen.
        assert_eq!(g.scrollback_len(), 1);
        g.resize(10, 2);
        assert_eq!(rows_of(&g), ["abcdefghij", "xy"]);
        assert_eq!(g.scrollback_len(), 0);
    }

    #[test]
    fn the_screen_scrolls_to_keep_the_cursor_when_wrapped_text_needs_more_rows() {
        let mut g = Grid::new(10, 3, 100);
        write(&mut g, "abcdefghij");
        g.carriage_return();
        g.line_feed();
        write(&mut g, "prompt");
        g.resize(5, 3);
        // Three lines of text on a three-row screen; nothing was lost.
        let all: Vec<String> = g
            .scrollback()
            .iter()
            .map(|l| row_text(l))
            .chain(rows_of(&g))
            .collect();
        assert_eq!(all, ["abcde", "fghij", "promp", "t"]);
        assert_eq!(g.cursor().0, 2);
    }

    #[test]
    fn the_alternate_screen_is_only_cut_and_the_main_one_comes_back_rewrapped() {
        let mut g = Grid::new(10, 3, 100);
        write(&mut g, "abcdefghij");
        g.enter_alt();
        g.set_cursor(1, 1);
        write(&mut g, "vim");
        g.resize(5, 3);
        assert_eq!(rows_of(&g), ["vim", "", ""]);
        g.resize(10, 3);
        g.leave_alt();
        assert_eq!(rows_of(&g)[0], "abcdefghij");
    }

    #[test]
    fn prints_and_wraps() {
        let mut g = Grid::new(3, 2, 10);
        for ch in "abcd".chars() {
            g.put_char(ch);
        }
        assert_eq!(g.cell(0, 0).ch, 'a');
        assert_eq!(g.cell(1, 0).ch, 'd');
    }

    #[test]
    fn scroll_up_fills_scrollback() {
        let mut g = Grid::new(4, 2, 10);
        g.put_char('1');
        g.newline();
        g.put_char('2');
        g.newline();
        g.put_char('3');
        assert_eq!(g.scrollback_len(), 1);
        assert_eq!(g.cell(0, 0).ch, '2');
        assert_eq!(g.cell(1, 0).ch, '3');
    }

    #[test]
    fn erase_line_partial() {
        let mut g = Grid::new(5, 1, 0);
        for ch in "abcde".chars() {
            g.put_char(ch);
        }
        g.set_cursor_col(3);
        g.erase_in_line(0);
        assert_eq!(g.cell(0, 1).ch, 'b');
        assert_eq!(g.cell(0, 2).ch, ' ');
        assert_eq!(g.cell(0, 4).ch, ' ');
    }
}

#[cfg(test)]
mod hardening_tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn row_text(g: &Grid, row: usize) -> String {
        g.screen()[row].iter().map(|c| c.ch).collect()
    }

    #[test]
    fn insert_chars_with_a_huge_count_is_fast_and_keeps_the_row_width() {
        let mut g = Grid::new(80, 3, 0);
        for ch in "hello".chars() {
            g.put_char(ch);
        }
        g.set_cursor(1, 1);
        let start = Instant::now();
        g.insert_chars(100_000);
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "insert_chars took {:?}",
            start.elapsed()
        );
        assert_eq!(g.screen()[0].len(), 80);
        // Everything was pushed past the right edge.
        assert_eq!(row_text(&g, 0).trim(), "");
    }

    #[test]
    fn insert_chars_still_shifts_text_right_and_drops_overflow() {
        let mut g = Grid::new(6, 1, 0);
        for ch in "abcdef".chars() {
            g.put_char(ch);
        }
        g.set_cursor(1, 2);
        g.insert_chars(2);
        assert_eq!(row_text(&g, 0), "a  bcd");
    }

    #[test]
    fn clone_visible_copies_the_screen_but_not_the_scrollback() {
        let mut g = Grid::new(10, 3, 100);
        for i in 0..50 {
            for ch in format!("line{i}").chars() {
                g.put_char(ch);
            }
            g.newline();
        }
        assert!(g.scrollback_len() > 0);

        let snapshot = g.clone_visible();
        assert_eq!(snapshot.scrollback_len(), 0);
        assert_eq!(snapshot.screen(), g.screen());
        assert_eq!(snapshot.cursor(), g.cursor());
        assert_eq!((snapshot.cols(), snapshot.rows()), (g.cols(), g.rows()));
        assert_eq!(snapshot.attrs, g.attrs);
    }

    fn rows_text(g: &Grid) -> Vec<String> {
        g.screen()
            .iter()
            .map(|l| {
                l.iter()
                    .map(|c| c.ch)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn shrinking_drops_blank_lines_below_the_cursor_first() {
        let mut g = Grid::new(10, 5, 10);
        for (i, w) in ["aaa", "bbb"].iter().enumerate() {
            g.set_cursor(i + 1, 1);
            for ch in w.chars() {
                g.put_char(ch);
            }
        }
        g.set_cursor(2, 4);
        g.resize(10, 2);
        assert_eq!(rows_text(&g), vec!["aaa", "bbb"]);
        assert_eq!(g.cursor(), (1, 3));
        assert_eq!(g.scrollback_len(), 0);
    }

    #[test]
    fn shrinking_a_full_screen_scrolls_the_top_and_follows_the_cursor() {
        let mut g = Grid::new(10, 4, 10);
        for (i, w) in ["aaa", "bbb", "ccc", "ddd"].iter().enumerate() {
            g.set_cursor(i + 1, 1);
            for ch in w.chars() {
                g.put_char(ch);
            }
        }
        g.set_cursor(4, 4);
        g.resize(10, 2);
        assert_eq!(rows_text(&g), vec!["ccc", "ddd"]);
        assert_eq!(g.cursor(), (1, 3));
        assert_eq!(g.scrollback_len(), 2);
    }

    #[test]
    fn growing_keeps_the_cursor_on_its_line() {
        let mut g = Grid::new(10, 2, 10);
        g.set_cursor(2, 1);
        g.put_char('x');
        g.resize(10, 5);
        assert_eq!(g.cursor(), (1, 1));
        assert_eq!(rows_text(&g)[1], "x");
    }
}
