//! Text selection over a [`Grid`], anchored to absolute line numbers so it
//! keeps pointing at the same text while output scrolls the screen.

use crate::cell::Cell;
use crate::grid::Grid;

/// How far a selection snaps while dragging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Granularity {
    /// Exactly the cells dragged over.
    Cell,
    /// Whole words (a double click).
    Word,
    /// Whole lines (a triple click).
    Line,
}

/// A point in the text: absolute line number and column.
pub type Point = (u64, usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    anchor: Point,
    head: Point,
    pub granularity: Granularity,
}

/// What a character is, for deciding where a word ends.
#[derive(PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Other,
}

fn class(cell: Option<&Cell>) -> Class {
    match cell.map(|c| c.ch) {
        None | Some(' ') | Some('\t') | Some('\0') => Class::Space,
        Some(c) if c.is_alphanumeric() || "_-./~:@%+=#?&".contains(c) => Class::Word,
        Some(_) => Class::Other,
    }
}

impl Selection {
    pub fn new(at: Point, granularity: Granularity) -> Self {
        Self {
            anchor: at,
            head: at,
            granularity,
        }
    }

    /// Move the free end, as the pointer drags.
    pub fn extend(&mut self, to: Point) {
        self.head = to;
    }

    /// True for a plain click that selected nothing yet.
    pub fn is_empty(&self) -> bool {
        self.granularity == Granularity::Cell && self.anchor == self.head
    }
}

impl Grid {
    /// First and last cell (inclusive) of the selection, with word and line
    /// snapping applied. `None` when the selection is empty.
    pub fn selection_span(&self, selection: &Selection) -> Option<(Point, Point)> {
        if selection.is_empty() {
            return None;
        }
        let (a, b) = if selection.anchor <= selection.head {
            (selection.anchor, selection.head)
        } else {
            (selection.head, selection.anchor)
        };
        let last_col = self.cols().saturating_sub(1);
        Some(match selection.granularity {
            Granularity::Cell => (a, b),
            Granularity::Line => ((a.0, 0), (b.0, last_col)),
            Granularity::Word => ((a.0, self.word_bounds(a).0), (b.0, self.word_bounds(b).1)),
        })
    }

    /// First and last column of the run of same-kind characters around `at`.
    pub fn word_bounds(&self, at: Point) -> (usize, usize) {
        let Some(line) = self.line_at(at.0) else {
            return (at.1, at.1);
        };
        let col = at.1.min(line.len().saturating_sub(1));
        let kind = class(line.get(col));
        let mut start = col;
        while start > 0 && class(line.get(start - 1)) == kind {
            start -= 1;
        }
        let mut end = col;
        while end + 1 < line.len() && class(line.get(end + 1)) == kind {
            end += 1;
        }
        (start, end)
    }

    /// The selected text: lines joined by newlines, trailing blanks trimmed.
    /// A line that wrapped at the edge continues in the next one without a
    /// newline, so the text is copied as it was written.
    pub fn selection_text(&self, selection: &Selection) -> String {
        let Some((start, end)) = self.selection_span(selection) else {
            return String::new();
        };
        let mut out = String::new();
        for abs in start.0..=end.0 {
            let Some(line) = self.line_at(abs) else {
                continue;
            };
            let from = if abs == start.0 { start.1 } else { 0 };
            let to = if abs == end.0 {
                end.1
            } else {
                line.len().saturating_sub(1)
            };
            let text: String = line
                .iter()
                .skip(from)
                .take((to + 1).saturating_sub(from))
                .map(|cell| cell.ch)
                .collect();
            let wraps = abs != end.0 && line.last().is_some_and(|cell| cell.wrap);
            if wraps {
                out.push_str(&text);
            } else {
                out.push_str(text.trim_end());
                if abs != end.0 {
                    out.push('\n');
                }
            }
        }
        out
    }

    /// Column of the last character of `row` that is not blank, if any.
    fn last_content_col(&self, row: usize) -> Option<usize> {
        self.screen()
            .get(row)?
            .iter()
            .rposition(|cell| !matches!(cell.ch, ' ' | '\t' | '\0'))
    }

    /// Like [`Grid::view`], with the selected cells marked.
    pub fn view_selected(
        &self,
        offset: usize,
        selection: Option<&Selection>,
    ) -> (Grid, Option<(usize, usize)>) {
        let (mut view, cursor) = self.view(offset);
        if let Some((start, end)) = selection.and_then(|s| self.selection_span(s)) {
            for row in 0..view.rows() {
                let abs = view.abs_row(row);
                if abs < start.0 || abs > end.0 {
                    continue;
                }
                let from = if abs == start.0 { start.1 } else { 0 };
                let to = if abs == end.0 { end.1 } else { view.cols() - 1 };
                // Blank space after the last character is not text: never shade it.
                let Some(last) = view.last_content_col(row) else {
                    continue;
                };
                let to = to.min(last);
                if from <= to {
                    view.select_cells(row, from, to);
                }
            }
        }
        (view, cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid_with(lines: &[&str], cols: usize, rows: usize, scrollback: usize) -> Grid {
        let mut g = Grid::new(cols, rows, scrollback);
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                g.newline();
            }
            for ch in line.chars() {
                g.put_char(ch);
            }
        }
        g
    }

    fn select(g: &Grid, a: (usize, usize), b: (usize, usize), kind: Granularity) -> Selection {
        let mut s = Selection::new((g.abs_row(a.0), a.1), kind);
        s.extend((g.abs_row(b.0), b.1));
        s
    }

    #[test]
    fn a_plain_click_selects_nothing() {
        let g = grid_with(&["hello"], 10, 3, 10);
        let s = Selection::new((g.abs_row(0), 2), Granularity::Cell);
        assert!(s.is_empty());
        assert_eq!(g.selection_text(&s), "");
    }

    #[test]
    fn dragging_selects_cells_in_either_direction() {
        let g = grid_with(&["hello world"], 20, 3, 10);
        let forward = select(&g, (0, 6), (0, 10), Granularity::Cell);
        assert_eq!(g.selection_text(&forward), "world");
        let backward = select(&g, (0, 10), (0, 6), Granularity::Cell);
        assert_eq!(g.selection_text(&backward), "world");
    }

    #[test]
    fn several_lines_are_joined_and_trailing_blanks_trimmed() {
        let g = grid_with(&["one", "two", "three"], 10, 5, 10);
        let s = select(&g, (0, 1), (2, 2), Granularity::Cell);
        assert_eq!(g.selection_text(&s), "ne\ntwo\nthr");
    }

    #[test]
    fn a_wrapped_line_is_copied_without_a_newline_where_it_was_cut() {
        // "abcdefghij" wrapped at 5 columns, then a line that did not wrap.
        let g = grid_with(&["abcdefghij", "xy"], 5, 4, 10);
        let all = select(&g, (0, 0), (2, 1), Granularity::Cell);
        assert_eq!(g.selection_text(&all), "abcdefghij\nxy");
        // Ending inside the first piece copies just that piece.
        let first = select(&g, (0, 1), (0, 3), Granularity::Cell);
        assert_eq!(g.selection_text(&first), "bcd");
        // Spaces at the cut are text: they are kept when the line goes on.
        let spaced = grid_with(&["ab   cdef"], 5, 3, 10);
        let s = select(&spaced, (0, 0), (1, 3), Granularity::Cell);
        assert_eq!(spaced.selection_text(&s), "ab   cdef");
    }

    #[test]
    fn a_double_click_snaps_to_the_word() {
        let g = grid_with(&["cd /usr/local/bin now"], 30, 3, 10);
        let s = Selection::new((g.abs_row(0), 6), Granularity::Word);
        // Not empty: a word selection always covers the word.
        let mut s2 = s;
        s2.extend((g.abs_row(0), 6));
        assert_eq!(g.selection_text(&s2), "/usr/local/bin");
        let first = select(&g, (0, 0), (0, 1), Granularity::Word);
        assert_eq!(g.selection_text(&first), "cd");
    }

    #[test]
    fn a_triple_click_selects_the_whole_line() {
        let g = grid_with(&["alpha beta", "gamma"], 20, 3, 10);
        let s = select(&g, (0, 3), (0, 3), Granularity::Line);
        assert_eq!(g.selection_text(&s), "alpha beta");
    }

    #[test]
    fn a_selection_follows_its_text_into_the_scrollback() {
        let mut g = grid_with(&["first", "second"], 10, 2, 10);
        let s = select(&g, (0, 0), (0, 4), Granularity::Cell);
        assert_eq!(g.selection_text(&s), "first");
        g.newline();
        g.put_char('x');
        g.newline();
        g.put_char('y');
        assert!(g.scrollback_len() >= 2);
        assert_eq!(g.selection_text(&s), "first");
    }

    #[test]
    fn text_that_fell_out_of_the_history_is_gone() {
        let mut g = grid_with(&["first"], 10, 1, 1);
        let s = select(&g, (0, 0), (0, 4), Granularity::Cell);
        for _ in 0..3 {
            g.newline();
            g.put_char('z');
        }
        assert_eq!(g.selection_text(&s), "");
    }

    #[test]
    fn the_view_scrolls_back_and_marks_the_selection() {
        let g = grid_with(&["one", "two", "three", "four"], 6, 2, 10);
        assert_eq!(g.scrollback_len(), 2);
        let s = select(&g, (0, 0), (0, 2), Granularity::Cell); // "thr"
        let (live, cursor) = g.view_selected(0, Some(&s));
        assert_eq!(live.cell(0, 0).ch, 't');
        assert!(live.cell(0, 0).attrs.selected && live.cell(0, 2).attrs.selected);
        assert!(!live.cell(0, 3).attrs.selected);
        assert_eq!(cursor, Some((1, 4)));
        // One line back the view is "two", "three": the selection moved to row 1.
        let (back, cursor) = g.view_selected(1, Some(&s));
        assert_eq!(back.cell(0, 0).ch, 't');
        assert!(!back.cell(0, 0).attrs.selected, "\"two\" is not selected");
        assert_eq!(back.cell(1, 0).ch, 't');
        assert!(back.cell(1, 0).attrs.selected && back.cell(1, 2).attrs.selected);
        assert_eq!(cursor, None, "the cursor row scrolled out of sight");
        // Asking for more than exists clamps to the oldest line.
        let (oldest, _) = g.view(99);
        assert_eq!(oldest.cell(0, 0).ch, 'o');
    }

    #[test]
    fn view_numbers_lines_like_the_grid() {
        let g = grid_with(&["a", "b", "c", "d"], 3, 2, 10);
        let (view, _) = g.view(1);
        assert_eq!(view.abs_row(0), g.abs_row(0) - 1);
        assert_eq!(view.abs_row(1), g.abs_row(0));
        assert_eq!(g.line_at(view.abs_row(0)).unwrap()[0].ch, 'b');
    }

    #[test]
    fn blank_space_after_the_text_is_never_shaded() {
        let g = grid_with(&["ab  cd", "", "x"], 10, 3, 0);
        let s = select(&g, (0, 0), (2, 9), Granularity::Cell);
        let (view, _) = g.view_selected(0, Some(&s));
        let shaded = |r, c| view.cell(r, c).attrs.selected;
        assert!(
            shaded(0, 0) && shaded(0, 2) && shaded(0, 5),
            "gaps inside text stay"
        );
        assert!(
            !shaded(0, 6) && !shaded(0, 9),
            "tail of a line is not shaded"
        );
        assert!(!shaded(1, 0) && !shaded(1, 5), "empty line is not shaded");
        assert!(shaded(2, 0) && !shaded(2, 1));
    }
}
