//! How far a pane is scrolled back into its history.

use crate::grid::Grid;

/// The scroll position of one pane. It stays on the same text while new output
/// arrives, and returns to the live screen on [`ScrollView::reset`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ScrollView {
    offset: usize,
    /// Absolute number of the top screen row when last looked at.
    top: u64,
}

impl ScrollView {
    /// Lines scrolled back; 0 is the live screen.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Account for output that arrived since the last call, so a view that is
    /// scrolled back keeps showing the same lines.
    pub fn sync(&mut self, grid: &Grid) {
        let top = grid.abs_row(0);
        if self.offset > 0 {
            self.offset += top.saturating_sub(self.top) as usize;
        }
        self.top = top;
        self.offset = self.offset.min(grid.scrollback_len());
    }

    /// Scroll `lines` towards older output.
    pub fn scroll_back(&mut self, lines: usize, grid: &Grid) {
        self.sync(grid);
        self.offset = (self.offset + lines).min(grid.scrollback_len());
    }

    /// Scroll `lines` towards the live screen.
    pub fn scroll_forward(&mut self, lines: usize, grid: &Grid) {
        self.sync(grid);
        self.offset = self.offset.saturating_sub(lines);
    }

    /// Scroll to `offset` lines back, as far as the history goes.
    pub fn set_offset(&mut self, offset: usize, grid: &Grid) {
        self.sync(grid);
        self.offset = offset.min(grid.scrollback_len());
    }

    /// Back to the live screen.
    pub fn reset(&mut self) {
        self.offset = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid_with_lines(count: usize, scrollback: usize) -> Grid {
        let mut g = Grid::new(4, 2, scrollback);
        for i in 0..count {
            if i > 0 {
                g.newline();
            }
            g.put_char(char::from(b'a' + (i % 26) as u8));
        }
        g
    }

    #[test]
    fn it_jumps_to_an_offset_within_the_history() {
        let g = grid_with_lines(6, 10); // 4 lines of history
        let mut v = ScrollView::default();
        v.set_offset(2, &g);
        assert_eq!(v.offset(), 2);
        v.set_offset(99, &g);
        assert_eq!(v.offset(), 4);
        v.set_offset(0, &g);
        assert_eq!(v.offset(), 0);
    }

    #[test]
    fn it_scrolls_within_the_history_and_no_further() {
        let g = grid_with_lines(6, 10); // 4 lines of history
        let mut v = ScrollView::default();
        v.scroll_back(3, &g);
        assert_eq!(v.offset(), 3);
        v.scroll_back(99, &g);
        assert_eq!(v.offset(), 4);
        v.scroll_forward(1, &g);
        assert_eq!(v.offset(), 3);
        v.scroll_forward(99, &g);
        assert_eq!(v.offset(), 0);
    }

    #[test]
    fn a_scrolled_view_keeps_its_text_while_output_arrives() {
        let mut g = grid_with_lines(6, 10);
        let mut v = ScrollView::default();
        v.scroll_back(2, &g);
        let (before, _) = g.view(v.offset());
        let first = before.cell(0, 0).ch;
        g.newline();
        g.put_char('x');
        g.newline();
        g.put_char('y');
        v.sync(&g);
        assert_eq!(v.offset(), 4);
        assert_eq!(g.view(v.offset()).0.cell(0, 0).ch, first);
    }

    #[test]
    fn the_live_screen_follows_the_output() {
        let mut g = grid_with_lines(3, 10);
        let mut v = ScrollView::default();
        v.sync(&g);
        g.newline();
        g.put_char('x');
        v.sync(&g);
        assert_eq!(v.offset(), 0);
    }

    #[test]
    fn reset_returns_to_the_live_screen() {
        let g = grid_with_lines(6, 10);
        let mut v = ScrollView::default();
        v.scroll_back(2, &g);
        v.reset();
        assert_eq!(v.offset(), 0);
    }
}
