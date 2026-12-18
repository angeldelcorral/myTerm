//! The tab bar as text runs and the pane dividers as lines, for the renderer.
//!
//! Pure functions from layout data to [`Run`]s, so what is drawn can be
//! checked without a window.

use myterm_core::layout::{Axis, Divider, Rect};

use crate::pointer::HEADER_ROWS;
use crate::renderer::{Rule, Run};

const ACCENT: (u8, u8, u8) = (0x89, 0xb4, 0xfa);
const DIM: (u8, u8, u8) = (0x6c, 0x70, 0x86);
/// Background of the active tab, a step lighter than the window.
const TAB_FILL: (u8, u8, u8) = (0x31, 0x32, 0x44);
/// Background of the tab being dragged, lighter than the active tab.
const LIFTED_FILL: (u8, u8, u8) = (0x45, 0x47, 0x5a);
/// The span index of the settings button, which is not a tab.
pub const SETTINGS_BUTTON: usize = usize::MAX;
/// The settings button at the left end of the bar: a cog.
const GEAR: &str = "\u{2699}";
/// Columns the cog's button takes: the glyph, drawn [`GEAR_SCALE`] times its
/// normal size, with some air on both sides.
const GEAR_COLS: usize = 6;
/// Blank columns before the cog glyph.
const GEAR_LEFT: usize = 2;
/// How many times larger than the text the cog is drawn. A cog's ink is about
/// 0.8 of its font size, so one and a half times leaves a margin all round
/// inside the two rows of the bar.
const GEAR_SCALE: f32 = 1.5;
/// The button after the last tab that opens a new one.
const NEW_TAB: &str = "  +  ";
/// Blank columns on each side of a tab's text.
const PAD: &str = "    ";
/// Marks every tab. It is drawn apart from the tab's text, larger than it, so
/// the text holds a blank in its place.
const BULLET: &str = "\u{2022}";
/// The active tab's bullet: a solid disc, drawn larger than the text.
const BULLET_ACTIVE: &str = "\u{25cf}";
/// How many times larger than the text the active bullet is drawn.
const BULLET_ACTIVE_SCALE: f32 = 1.25;
/// Columns before the bullet in a tab's text.
const BULLET_COL: usize = 4;
/// The end of a tab's text: the close button with air around it.
const CLOSE_TAIL: &str = "  \u{00d7} ";
/// Width of every tab's label field, in characters. Tabs are all this wide,
/// whatever they show.
pub const MAX_LABEL: usize = 20;

/// Background of the header of the pane that has the keyboard.
const HEADER_FOCUSED: (u8, u8, u8) = TAB_FILL;
/// Background of the header of the other panes.
const HEADER_FILL: (u8, u8, u8) = (0x27, 0x28, 0x39);
/// Background of the zone a dragged pane would land in.
const DROP_FILL: (u8, u8, u8) = (0x3b, 0x4f, 0x7a);
/// Columns the close button of a pane's header takes: the `x` with air around.
const HEADER_CLOSE_COLS: u16 = 3;

/// Height of the tab bar, in rows. The label sits in the middle of it.
pub const BAR_ROWS: u16 = 2;

/// A tab's text: a blank for the bullet and its label, with room around.
fn tab_text(label: &str) -> String {
    let name = if label.chars().count() > MAX_LABEL {
        let kept: String = label.chars().take(MAX_LABEL - 1).collect();
        format!("{kept}\u{2026}")
    } else {
        label.to_string()
    };
    format!("{PAD}  {name:<MAX_LABEL$}{CLOSE_TAIL}", name = name)
}

/// Where each visible tab sits in a bar `cols` wide: its index, first column
/// and width. The active tab is always visible; tabs scroll out of view on the
/// left when they do not fit.
pub fn tab_spans(cols: usize, labels: &[String], active: usize) -> Vec<(usize, usize, usize)> {
    let gear = GEAR_COLS;
    if cols < gear {
        return Vec::new();
    }
    let mut spans = vec![(SETTINGS_BUTTON, 0, gear)];
    let cols = cols - gear;
    let widths: Vec<usize> = labels
        .iter()
        .map(|label| tab_text(label).chars().count())
        .collect();
    // The first visible tab is the leftmost one that still leaves room for
    // everything up to and including the active tab.
    let active = active.min(labels.len().saturating_sub(1));
    let first = if labels.is_empty() {
        0
    } else {
        (0..=active)
            .find(|&start| widths[start..=active].iter().sum::<usize>() <= cols)
            .unwrap_or(active)
    };

    let mut col = 0;
    for (index, label) in labels.iter().enumerate().skip(first) {
        let is_active = index == active;
        let width = tab_text(label).chars().take(cols - col).count();
        if width < widths[index] && !is_active {
            break;
        }
        spans.push((index, gear + col, width));
        col += width;
        if col >= cols {
            break;
        }
    }
    // The `+` button comes after the last tab, as a tab one past the end.
    if col + NEW_TAB.chars().count() <= cols {
        spans.push((labels.len(), gear + col, NEW_TAB.chars().count()));
    }
    spans
}

/// The tab at column `col` of the bar, if any.
pub fn tab_at(spans: &[(usize, usize, usize)], col: usize) -> Option<usize> {
    spans
        .iter()
        .find(|(_, start, width)| col >= *start && col < start + width)
        .map(|(index, _, _)| *index)
}

/// Whether the tab at span `index` is drawn in full, close button included:
/// every tab's text has the same width whatever its label.
fn drawn_in_full(index: usize, width: usize) -> bool {
    index != SETTINGS_BUTTON && width == tab_text("").chars().count()
}

/// The tab whose close button is at column `col` of the bar, if any. The
/// button is the `x` and the blank column on each side of it.
pub fn close_at(spans: &[(usize, usize, usize)], col: usize) -> Option<usize> {
    spans
        .iter()
        .find(|&&(index, start, width)| {
            let end = start + width;
            drawn_in_full(index, width) && col + 3 >= end && col < end
        })
        .map(|(index, _, _)| *index)
}

/// The tab bar for a window `cols` wide: one run per visible tab. The active
/// tab is accented.
#[cfg(test)]
pub fn tab_bar(cols: usize, labels: &[String], active: usize) -> Vec<Run> {
    tab_bar_dragging(cols, labels, active, None)
}

/// Like [`tab_bar`], while a tab is being dragged: `drag` is the dragged tab's
/// position, drawn lifted so it is seen travelling.
pub fn tab_bar_dragging(
    cols: usize,
    labels: &[String],
    active: usize,
    drag: Option<usize>,
) -> Vec<Run> {
    tab_spans(cols, labels, active)
        .into_iter()
        .map(|(index, col, width)| {
            let is_active = index == active;
            if index == SETTINGS_BUTTON {
                return Run {
                    col: col + GEAR_LEFT,
                    row: 0,
                    text: GEAR.to_string(),
                    color: DIM,
                    bold: false,
                    fill: None,
                    rows: usize::from(BAR_ROWS),
                    scale: GEAR_SCALE,
                };
            }
            if index >= labels.len() {
                return Run {
                    col,
                    row: 0,
                    text: NEW_TAB.to_string(),
                    color: ACCENT,
                    bold: true,
                    fill: None,
                    rows: usize::from(BAR_ROWS),
                    scale: 1.0,
                };
            }
            let lifted = drag == Some(index);
            Run {
                col,
                row: 0,
                text: tab_text(&labels[index]).chars().take(width).collect(),
                color: if is_active { ACCENT } else { DIM },
                bold: is_active,
                fill: if lifted {
                    Some(LIFTED_FILL)
                } else {
                    is_active.then_some(TAB_FILL)
                },
                rows: usize::from(BAR_ROWS),
                scale: 1.0,
            }
        })
        .collect()
}

/// The bullet of every visible tab: a larger, bright, bold disc on the active
/// one, the small dim bullet on the others. Drawn over the tab bar's text.
pub fn tab_dots(cols: usize, labels: &[String], active: usize) -> Vec<Run> {
    tab_spans(cols, labels, active)
        .into_iter()
        .filter(|&(index, _, width)| index < labels.len() && width > BULLET_COL)
        .map(|(index, col, _)| {
            let is_active = index == active;
            Run {
                col: col + BULLET_COL,
                row: 0,
                text: if is_active { BULLET_ACTIVE } else { BULLET }.to_string(),
                color: if is_active { ACCENT } else { DIM },
                bold: is_active,
                fill: None,
                rows: usize::from(BAR_ROWS),
                scale: if is_active { BULLET_ACTIVE_SCALE } else { 1.0 },
            }
        })
        .collect()
}

/// Whether column `col` of a pane `rect`'s header is on its close button.
pub fn header_close_at(rect: Rect, col: u16) -> bool {
    let end = u32::from(rect.col) + u32::from(rect.cols);
    rect.cols > HEADER_CLOSE_COLS
        && u32::from(col) + u32::from(HEADER_CLOSE_COLS) >= end
        && u32::from(col) < end
}

/// The header of the pane at `rect`: its `label` on the left and the close
/// button on the right, over the pane's whole width. `lifted` while the pane
/// is being dragged.
pub fn pane_header(rect: Rect, label: &str, focused: bool, lifted: bool) -> Run {
    let cols = usize::from(rect.cols);
    let tail = if cols > usize::from(HEADER_CLOSE_COLS) {
        " \u{00d7} "
    } else {
        ""
    };
    let room = cols.saturating_sub(tail.chars().count() + 2);
    let name: String = if label.chars().count() > room {
        let kept: String = label.chars().take(room.saturating_sub(1)).collect();
        if room == 0 {
            String::new()
        } else {
            format!("{kept}\u{2026}")
        }
    } else {
        label.to_string()
    };
    let text = format!("  {name:<room$}{tail}");
    Run {
        col: usize::from(rect.col),
        row: usize::from(rect.row),
        text: text.chars().take(cols).collect(),
        color: if focused { ACCENT } else { DIM },
        bold: focused,
        fill: Some(if lifted {
            LIFTED_FILL
        } else if focused {
            HEADER_FOCUSED
        } else {
            HEADER_FILL
        }),
        rows: usize::from(HEADER_ROWS),
        scale: 1.0,
    }
}

/// A block over `rect` that shows where a dragged pane would land.
pub fn drop_zone(rect: Rect) -> Run {
    Run {
        col: usize::from(rect.col),
        row: usize::from(rect.row),
        text: " ".repeat(usize::from(rect.cols)),
        color: ACCENT,
        bold: false,
        fill: Some(DROP_FILL),
        rows: usize::from(rect.rows),
        scale: 1.0,
    }
}

/// The lines between panes, all alike.
pub fn dividers(dividers: &[Divider]) -> Vec<Rule> {
    dividers
        .iter()
        .map(|divider| {
            let rect = divider.rect;
            let vertical = divider.axis == Axis::SideBySide;
            Rule {
                col: usize::from(rect.col),
                row: usize::from(rect.row),
                cols: if vertical { 1 } else { usize::from(rect.cols) },
                rows: if vertical { usize::from(rect.rows) } else { 1 },
                vertical,
                color: DIM,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }
    fn width(run: &Run) -> usize {
        run.text.chars().count()
    }
    const fn r(col: u16, row: u16, cols: u16, rows: u16) -> Rect {
        Rect {
            col,
            row,
            cols,
            rows,
        }
    }

    #[test]
    fn a_pane_header_spans_its_width_with_the_label_and_a_close_button() {
        let rect = r(10, 2, 30, 20);
        let header = pane_header(rect, "zsh", true, false);
        assert_eq!(
            (header.col, header.row, header.rows),
            (10, 2, usize::from(HEADER_ROWS))
        );
        assert_eq!(header.text.chars().count(), 30);
        assert!(header.text.starts_with("  zsh"));
        assert!(header.text.ends_with(" \u{00d7} "));
        assert!(header.bold);
        assert_ne!(header.fill, pane_header(rect, "zsh", false, false).fill);
        assert_ne!(header.fill, pane_header(rect, "zsh", true, true).fill);
        let long = pane_header(r(0, 0, 12, 5), "a-very-long-name", false, false);
        assert_eq!(long.text.chars().count(), 12);
        assert!(long.text.contains('\u{2026}'), "a long label is cut");
        assert!(long.text.ends_with(" \u{00d7} "), "the button stays");
    }

    #[test]
    fn the_close_button_is_the_last_three_columns_of_a_header() {
        let rect = r(10, 2, 30, 20);
        assert!(header_close_at(rect, 37) && header_close_at(rect, 39));
        assert!(!header_close_at(rect, 36) && !header_close_at(rect, 40));
        assert!(!header_close_at(r(0, 0, 3, 5), 1), "no room for a button");
    }

    #[test]
    fn a_drop_zone_covers_the_cells_it_marks() {
        let zone = drop_zone(r(5, 3, 20, 8));
        assert_eq!((zone.col, zone.row, zone.rows), (5, 3, 8));
        assert_eq!(zone.text.chars().count(), 20);
        assert!(zone.fill.is_some());
    }

    #[test]
    fn a_dragged_tab_is_drawn_lifted_and_the_active_one_is_bold() {
        let names = labels(&["a", "b", "c"]);
        let plain = tab_bar(200, &names, 2);
        let drag = tab_bar_dragging(200, &names, 2, Some(2));
        assert!(plain[3].text.contains("  c"));
        assert!(
            plain[3].bold && !plain[1].bold,
            "only the active tab is bold"
        );
        assert_ne!(plain[3].fill, drag[3].fill);
        // The others are untouched.
        assert_eq!(plain[1], drag[1]);
        assert_eq!(plain[2], drag[2]);
    }

    /// The bar without the settings button, which is not a tab.
    fn bar(cols: usize, labels: &[String], active: usize) -> Vec<Run> {
        tab_bar(cols, labels, active).into_iter().skip(1).collect()
    }

    fn spans(cols: usize, labels: &[String], active: usize) -> Vec<(usize, usize, usize)> {
        tab_spans(cols, labels, active)[1..].to_vec()
    }

    #[test]
    fn the_settings_button_is_the_first_thing_in_the_bar_and_the_tabs_follow_it() {
        let names = labels(&["zsh", "bash"]);
        let all = tab_spans(80, &names, 0);
        let gear = GEAR_COLS;
        assert_eq!(all[0], (SETTINGS_BUTTON, 0, gear));
        assert_eq!(all[1].1, gear, "the first tab starts after the button");
        assert_eq!(tab_at(&all, 0), Some(SETTINGS_BUTTON));
        assert_eq!(tab_at(&all, gear - 1), Some(SETTINGS_BUTTON));
        assert_eq!(tab_at(&all, gear), Some(0));
        let runs = tab_bar(80, &names, 0);
        assert_eq!(runs[0].text.trim(), "\u{2699}");
        assert_eq!(runs[0].col, GEAR_LEFT);
        assert_eq!(runs[0].fill, None);
        assert!(
            runs[0].scale > 1.0,
            "the cog is drawn larger than the text"
        );
        assert_eq!(runs[0].rows, usize::from(BAR_ROWS));
    }

    #[test]
    fn the_settings_button_stays_when_there_are_no_tabs_and_vanishes_in_a_tiny_bar() {
        assert_eq!(tab_spans(80, &[], 0)[0].0, SETTINGS_BUTTON);
        assert!(tab_spans(2, &labels(&["zsh"]), 0).is_empty());
    }

    #[test]
    fn each_tab_starts_with_a_bullet_and_only_the_active_one_is_bold() {
        let runs = bar(120, &labels(&["zsh", "bash", "fish"]), 1);
        let texts: Vec<String> = runs.iter().map(|x| x.text.clone()).collect();
        assert_eq!(
            texts,
            vec![
                format!("      {:<20}  \u{00d7} ", "zsh"),
                format!("      {:<20}  \u{00d7} ", "bash"),
                format!("      {:<20}  \u{00d7} ", "fish"),
                "  +  ".to_string()
            ]
        );
        assert!(runs.iter().all(|x| x.row == 0));
        let bold: Vec<bool> = runs.iter().map(|x| x.bold).collect();
        assert_eq!(&bold[..3], &[false, true, false]);
    }

    #[test]
    fn only_the_active_tab_has_a_large_bright_dot() {
        let names = labels(&["zsh", "bash", "fish"]);
        let dots = tab_dots(120, &names, 1);
        let spans = tab_spans(120, &names, 1);
        assert_eq!(dots.len(), 3);
        for (dot, &(_, col, _)) in dots.iter().zip(&spans[1..]) {
            assert_eq!(dot.col, col + 4);
        }
        let looks: Vec<_> = dots
            .iter()
            .map(|d| (d.text.as_str(), d.scale, d.color, d.bold))
            .collect();
        assert_eq!(
            looks,
            vec![
                ("\u{2022}", 1.0, DIM, false),
                ("\u{25cf}", 1.25, ACCENT, true),
                ("\u{2022}", 1.0, DIM, false)
            ]
        );
    }

    #[test]
    fn every_tab_is_as_wide_as_the_others_whatever_it_shows() {
        let names = labels(&["a", "a-much-longer-name-than-fits", "/x/y"]);
        let spans = spans(200, &names, 0);
        let tabs: Vec<usize> = spans
            .iter()
            .filter(|(i, _, _)| *i < names.len())
            .map(|(_, _, w)| *w)
            .collect();
        assert_eq!(tabs.len(), 3);
        assert!(tabs.iter().all(|w| *w == tabs[0]), "{tabs:?}");
    }

    #[test]
    fn tabs_sit_side_by_side_from_the_left_edge() {
        let runs = bar(80, &labels(&["zsh", "bash"]), 0);
        assert_eq!(runs[0].col, GEAR_COLS, "right after the button");
        assert_eq!(runs[1].col, runs[0].col + width(&runs[0]));
    }

    #[test]
    fn only_the_active_tab_has_a_background_fill() {
        let runs = bar(120, &labels(&["zsh", "bash", "fish"]), 1);
        let fills: Vec<Option<(u8, u8, u8)>> = runs.iter().map(|r| r.fill).collect();
        assert_eq!(fills, vec![None, Some(TAB_FILL), None, None]);
    }

    #[test]
    fn the_active_tab_is_accented_and_bold_the_others_are_dim() {
        let runs = bar(80, &labels(&["zsh", "bash"]), 1);
        assert_eq!((runs[1].color, runs[1].bold), (ACCENT, true));
        assert_eq!((runs[0].color, runs[0].bold), (DIM, false));
    }

    #[test]
    fn each_tab_ends_with_a_close_button_that_clicks_close_that_tab() {
        let names = labels(&["zsh", "bash"]);
        let all = tab_spans(120, &names, 0);
        let (_, start, width) = all[1];
        let cross = start + width - 2;
        assert_eq!(close_at(&all, cross), Some(0));
        assert_eq!(close_at(&all, cross - 1), Some(0), "blank before the x");
        assert_eq!(close_at(&all, cross + 1), Some(0), "blank after the x");
        assert_eq!(close_at(&all, cross - 2), None, "the label selects the tab");
        let (_, next, next_width) = all[2];
        assert_eq!(close_at(&all, next + next_width - 2), Some(1));
        assert_eq!(close_at(&all, next), None, "the next tab's start");
    }

    #[test]
    fn the_gear_and_the_plus_have_no_close_button() {
        let all = tab_spans(120, &labels(&["zsh"]), 0);
        let (_, gear, gear_width) = all[0];
        let (_, plus, plus_width) = all[2];
        assert_eq!(close_at(&all, gear + gear_width - 1), None);
        assert_eq!(close_at(&all, plus + plus_width - 1), None);
    }

    #[test]
    fn a_tab_cut_short_by_the_window_has_no_close_button() {
        let all = tab_spans(GEAR_COLS + 12, &labels(&["zsh"]), 0);
        let (_, start, width) = all[1];
        assert!(width < 30);
        assert_eq!(close_at(&all, start + width - 1), None);
    }

    #[test]
    fn a_long_label_is_cut_with_an_ellipsis() {
        let runs = bar(
            80,
            &labels(&["/home/user/projects/a-very-long-directory-name"]),
            0,
        );
        assert_eq!(
            runs[0].text,
            format!("      {}\u{2026}  \u{00d7} ", "/home/user/projects")
        );
    }

    #[test]
    fn when_tabs_do_not_fit_the_active_one_stays_visible_and_nothing_overflows() {
        let names = labels(&["one", "two", "three", "four", "five", "six"]);
        for active in 0..names.len() {
            let runs = tab_bar(24, &names, active);
            assert!(
                runs.iter().any(|x| x.fill.is_some()),
                "active tab {active} must be drawn"
            );
            for run in &runs {
                assert!(run.col + width(run) <= 24, "{run:?} overflows 24 columns");
            }
        }
    }

    #[test]
    fn a_side_by_side_divider_is_one_vertical_rule_over_all_its_rows() {
        let d = Divider {
            axis: Axis::SideBySide,
            rect: r(40, 1, 1, 3),
        };
        let rules = dividers(&[d]);
        assert_eq!(rules.len(), 1);
        let rule = rules[0];
        assert!(rule.vertical);
        assert_eq!((rule.col, rule.row, rule.cols, rule.rows), (40, 1, 1, 3));
    }

    #[test]
    fn a_stacked_divider_is_one_horizontal_rule_over_all_its_columns() {
        let d = Divider {
            axis: Axis::Stacked,
            rect: r(0, 13, 6, 1),
        };
        let rules = dividers(&[d]);
        assert_eq!(rules.len(), 1);
        let rule = rules[0];
        assert!(!rule.vertical);
        assert_eq!((rule.col, rule.row, rule.cols, rule.rows), (0, 13, 6, 1));
    }

    #[test]
    fn every_divider_is_drawn_the_same_whichever_pane_has_the_focus() {
        let vertical = Divider {
            axis: Axis::SideBySide,
            rect: r(40, 1, 1, 24),
        };
        let horizontal = Divider {
            axis: Axis::Stacked,
            rect: r(41, 13, 40, 1),
        };
        let rules = dividers(&[vertical, horizontal]);
        assert!(rules.iter().all(|rule| rule.color == DIM));
    }

    #[test]
    fn a_click_column_maps_to_the_tab_drawn_there() {
        let labels: Vec<String> = ["zsh", "bash", "fish"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let spans = tab_spans(80, &labels, 0);
        let runs = tab_bar(80, &labels, 0);
        // Every column of every drawn run maps back to that run's tab.
        for (run, (index, _, _)) in runs.iter().zip(&spans) {
            for offset in 0..run.text.chars().count() {
                assert_eq!(tab_at(&spans, run.col + offset), Some(*index));
            }
        }
        assert_eq!(tab_at(&spans, 79), None, "past the last tab is empty bar");
    }

    #[test]
    fn scrolled_tab_bars_map_clicks_to_the_visible_tabs() {
        let labels: Vec<String> = (0..6).map(|i| format!("shell{i}")).collect();
        let spans = tab_spans(30, &labels, 5);
        assert_eq!(spans.iter().map(|s| s.0).filter(|i| *i < 6).max(), Some(5));
        assert!(spans[0].0 > 0, "early tabs scrolled out");
        assert_eq!(tab_at(&spans, spans[0].1), Some(spans[0].0));
    }

    #[test]
    fn a_plus_button_follows_the_last_tab_even_with_a_single_tab() {
        let labels = vec!["zsh".to_string()];
        let spans = spans(80, &labels, 0);
        assert_eq!(spans.len(), 2, "the tab and the button");
        let (index, col, width) = spans[1];
        assert_eq!(index, labels.len(), "one past the last tab");
        assert_eq!(col, spans[0].1 + spans[0].2, "right after it");
        assert_eq!(tab_at(&spans, col + width - 1), Some(1));
        let runs = bar(80, &labels, 0);
        assert_eq!(runs[1].text.trim(), "+");
        assert!(runs.iter().all(|r| r.rows == usize::from(BAR_ROWS)));
        assert_eq!(runs[1].col, col);
    }

    #[test]
    fn the_plus_button_is_left_out_when_it_does_not_fit() {
        let labels = vec!["zsh".to_string()];
        let tab_width = spans(80, &labels, 0)[0].2;
        let gear = GEAR_COLS;
        let with_gap = tab_spans(gear + tab_width + 2, &labels, 0);
        assert_eq!(with_gap.len(), 2, "the gear and the tab, no button");
    }
}
