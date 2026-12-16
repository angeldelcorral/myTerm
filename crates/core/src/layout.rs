//! Pane layout: a binary tree of splits that divides a rectangle of cells.
//!
//! Pure data and arithmetic, no GUI and no sessions: the application maps
//! [`PaneId`]s to its own sessions and asks the layout where each one goes.
//! A divider takes one cell between two panes.

/// Identifies a pane. The caller chooses the values; they must be unique.
pub type PaneId = u64;

/// Fewest columns a pane may have.
pub const MIN_COLS: u16 = 4;
/// Fewest rows a pane may have.
pub const MIN_ROWS: u16 = 2;

/// How two panes sit next to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// One pane left of the other; the divider is a vertical line.
    SideBySide,
    /// One pane above the other; the divider is a horizontal line.
    Stacked,
}

/// A direction on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// A rectangle of cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub col: u16,
    pub row: u16,
    pub cols: u16,
    pub rows: u16,
}

/// The line between two panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Divider {
    /// The axis of the split this line belongs to.
    pub axis: Axis,
    /// One cell wide for [`Axis::SideBySide`], one cell high for [`Axis::Stacked`].
    pub rect: Rect,
}

#[derive(Clone)]
enum Node {
    Leaf(PaneId),
    Split {
        axis: Axis,
        /// Share of the available space given to `a`, in `0.0..=1.0`.
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

/// The panes of one tab and which one has the keyboard.
pub struct Layout {
    root: Node,
    focused: PaneId,
}

impl Rect {
    fn right(&self) -> u16 {
        self.col.saturating_add(self.cols)
    }
    fn bottom(&self) -> u16 {
        self.row.saturating_add(self.rows)
    }
}

/// Size of the first child: its share of `total`, kept at or above `min` on
/// both sides whenever the space allows it.
fn first_size(total: u16, ratio: f32, min: u16) -> u16 {
    let want = (f32::from(total) * ratio).round() as u16;
    if total >= min.saturating_mul(2) {
        want.clamp(min, total - min)
    } else {
        total / 2
    }
}

/// The two children of a split of `area`, and the divider between them.
fn child_rects(axis: Axis, area: Rect, ratio: f32) -> (Rect, Rect, Rect) {
    match axis {
        Axis::SideBySide => {
            let total = area.cols.saturating_sub(1);
            let a = first_size(total, ratio, MIN_COLS);
            let first = Rect { cols: a, ..area };
            let divider = Rect {
                col: area.col.saturating_add(a),
                cols: 1.min(area.cols),
                ..area
            };
            let second = Rect {
                col: area.col.saturating_add(a).saturating_add(1),
                cols: total - a,
                ..area
            };
            (first, second, divider)
        }
        Axis::Stacked => {
            let total = area.rows.saturating_sub(1);
            let a = first_size(total, ratio, MIN_ROWS);
            let first = Rect { rows: a, ..area };
            let divider = Rect {
                row: area.row.saturating_add(a),
                rows: 1.min(area.rows),
                ..area
            };
            let second = Rect {
                row: area.row.saturating_add(a).saturating_add(1),
                rows: total - a,
                ..area
            };
            (first, second, divider)
        }
    }
}

fn contains(node: &Node, pane: PaneId) -> bool {
    match node {
        Node::Leaf(p) => *p == pane,
        Node::Split { a, b, .. } => contains(a, pane) || contains(b, pane),
    }
}

fn first_leaf(node: &Node) -> PaneId {
    match node {
        Node::Leaf(p) => *p,
        Node::Split { a, .. } => first_leaf(a),
    }
}

fn collect(node: &Node, area: Rect, rects: &mut Vec<(PaneId, Rect)>, dividers: &mut Vec<Divider>) {
    match node {
        Node::Leaf(p) => rects.push((*p, area)),
        Node::Split { axis, ratio, a, b } => {
            let (first, second, divider) = child_rects(*axis, area, *ratio);
            collect(a, first, rects, dividers);
            dividers.push(Divider {
                axis: *axis,
                rect: divider,
            });
            collect(b, second, rects, dividers);
        }
    }
}

/// How many equal shares `node` takes in a row of splits on `axis`: every
/// leaf, and every split on the other axis, counts as one.
fn shares(node: &Node, axis: Axis) -> u32 {
    match node {
        Node::Split {
            axis: own, a, b, ..
        } if *own == axis => shares(a, axis) + shares(b, axis),
        _ => 1,
    }
}

/// Replace the leaf `target` with a split holding it and `new` (before it when
/// `before`, else after), then give the
/// panes of the row of same-axis splits around it equal space. `None` when
/// `target` is not in this subtree; `Some(true)` while every split from the
/// new one up to `node` is on `axis`, which are the ones to even out.
fn split_leaf(
    node: &mut Node,
    target: PaneId,
    axis: Axis,
    new: PaneId,
    before: bool,
) -> Option<bool> {
    if matches!(node, Node::Leaf(p) if *p == target) {
        let (a, b) = if before { (new, target) } else { (target, new) };
        *node = Node::Split {
            axis,
            ratio: 0.5,
            a: Box::new(Node::Leaf(a)),
            b: Box::new(Node::Leaf(b)),
        };
        return Some(true);
    }
    let Node::Split {
        axis: own,
        ratio,
        a,
        b,
    } = node
    else {
        return None;
    };
    let in_row = split_leaf(a, target, axis, new, before)
        .or_else(|| split_leaf(b, target, axis, new, before))?;
    if in_row && *own == axis {
        let (first, second) = (shares(a, axis), shares(b, axis));
        *ratio = first as f32 / (first + second) as f32;
        Some(true)
    } else {
        Some(false)
    }
}

/// The tree without `pane`, or `None` when `node` was that leaf.
fn remove(node: Node, pane: PaneId) -> Option<Node> {
    match node {
        Node::Leaf(p) => (p != pane).then_some(Node::Leaf(p)),
        Node::Split { axis, ratio, a, b } => match (remove(*a, pane), remove(*b, pane)) {
            (Some(a), Some(b)) => Some(Node::Split {
                axis,
                ratio,
                a: Box::new(a),
                b: Box::new(b),
            }),
            (one, other) => one.or(other),
        },
    }
}

/// The first pane of the subtree that takes over when `pane` is removed.
fn sibling_of(node: &Node, pane: PaneId) -> Option<PaneId> {
    let Node::Split { a, b, .. } = node else {
        return None;
    };
    if matches!(**a, Node::Leaf(p) if p == pane) {
        return Some(first_leaf(b));
    }
    if matches!(**b, Node::Leaf(p) if p == pane) {
        return Some(first_leaf(a));
    }
    sibling_of(a, pane).or_else(|| sibling_of(b, pane))
}

/// Flip the split that directly holds `target` from side by side to stacked,
/// or back. `Some(true)` once flipped, `Some(false)` when the flipped halves
/// would be below the minimum, `None` when `target` is not in this subtree.
fn flip_parent(node: &mut Node, area: Rect, target: PaneId) -> Option<bool> {
    let Node::Split { axis, ratio, a, b } = node else {
        return None;
    };
    let holds = |n: &Node| matches!(n, Node::Leaf(p) if *p == target);
    if holds(a) || holds(b) {
        let flipped = match axis {
            Axis::SideBySide => Axis::Stacked,
            Axis::Stacked => Axis::SideBySide,
        };
        let fits = match flipped {
            Axis::SideBySide => area.cols > 2 * MIN_COLS,
            Axis::Stacked => area.rows > 2 * MIN_ROWS,
        };
        if fits {
            *axis = flipped;
        }
        return Some(fits);
    }
    let (first, second, _) = child_rects(*axis, area, *ratio);
    flip_parent(a, first, target).or_else(|| flip_parent(b, second, target))
}

/// Move the nearest split on `axis` above `target`. `Some(true)` once a split
/// handled it, `Some(false)` while the target is below but none matched yet,
/// `None` when the target is not in this subtree.
fn resize(node: &mut Node, area: Rect, target: PaneId, axis: Axis, delta: i32) -> Option<bool> {
    let Node::Split {
        axis: own,
        ratio,
        a,
        b,
    } = node
    else {
        return matches!(node, Node::Leaf(p) if *p == target).then_some(false);
    };
    let (first, second, _) = child_rects(*own, area, *ratio);
    let inner = if contains(a, target) {
        resize(a, first, target, axis, delta)
    } else if contains(b, target) {
        resize(b, second, target, axis, delta)
    } else {
        return None;
    };
    if inner == Some(true) || *own != axis {
        return inner;
    }
    let (extent, min, current) = match axis {
        Axis::SideBySide => (area.cols.saturating_sub(1), MIN_COLS, first.cols),
        Axis::Stacked => (area.rows.saturating_sub(1), MIN_ROWS, first.rows),
    };
    if extent >= min.saturating_mul(2) {
        let wanted = (i32::from(current) + delta).clamp(i32::from(min), i32::from(extent - min));
        *ratio = wanted as f32 / f32::from(extent);
    }
    Some(true)
}

/// Move the split whose divider is `divider` so the divider lands on `to`
/// (a column for side-by-side, a row for stacked), within the minimum sizes.
/// Returns where the divider is afterwards, or `None` when no split has it.
fn drag(node: &mut Node, area: Rect, divider: Rect, to: u16) -> Option<Rect> {
    let Node::Split { axis, ratio, a, b } = node else {
        return None;
    };
    let (first, second, own) = child_rects(*axis, area, *ratio);
    if own == divider {
        let (extent, min, offset) = match axis {
            Axis::SideBySide => (
                area.cols.saturating_sub(1),
                MIN_COLS,
                to.saturating_sub(area.col),
            ),
            Axis::Stacked => (
                area.rows.saturating_sub(1),
                MIN_ROWS,
                to.saturating_sub(area.row),
            ),
        };
        if extent >= min.saturating_mul(2) {
            let wanted = i32::from(offset).clamp(i32::from(min), i32::from(extent - min));
            *ratio = wanted as f32 / f32::from(extent);
        }
        return Some(child_rects(*axis, area, *ratio).2);
    }
    drag(a, first, divider, to).or_else(|| drag(b, second, divider, to))
}

/// Where a pane dropped on another one goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// Beside the pane, on this side of it, taking half of its space.
    Edge(Direction),
    /// In its place: the two panes trade places.
    Center,
}

/// The zone of `rect` that the cell `(col, row)` falls in: the middle half
/// swaps, anything else belongs to the nearest side.
pub fn zone_at(rect: Rect, col: u16, row: u16) -> Zone {
    let x = (f32::from(col.saturating_sub(rect.col)) + 0.5) / f32::from(rect.cols.max(1));
    let y = (f32::from(row.saturating_sub(rect.row)) + 0.5) / f32::from(rect.rows.max(1));
    if (0.25..=0.75).contains(&x) && (0.25..=0.75).contains(&y) {
        return Zone::Center;
    }
    let sides = [
        (x, Direction::Left),
        (1.0 - x, Direction::Right),
        (y, Direction::Up),
        (1.0 - y, Direction::Down),
    ];
    let nearest = sides
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(Direction::Left, |(_, side)| side);
    Zone::Edge(nearest)
}

/// The part of `rect` that a drop in `zone` would fill.
pub fn zone_rect(rect: Rect, zone: Zone) -> Rect {
    let (half_cols, half_rows) = (rect.cols / 2, rect.rows / 2);
    match zone {
        Zone::Center => rect,
        Zone::Edge(Direction::Left) => Rect {
            cols: half_cols,
            ..rect
        },
        Zone::Edge(Direction::Right) => Rect {
            col: rect.col + rect.cols - half_cols,
            cols: half_cols,
            ..rect
        },
        Zone::Edge(Direction::Up) => Rect {
            rows: half_rows,
            ..rect
        },
        Zone::Edge(Direction::Down) => Rect {
            row: rect.row + rect.rows - half_rows,
            rows: half_rows,
            ..rect
        },
    }
}

/// Trade the places of the leaves `x` and `y`.
fn swap_leaves(node: &mut Node, x: PaneId, y: PaneId) {
    match node {
        Node::Leaf(p) if *p == x => *p = y,
        Node::Leaf(p) if *p == y => *p = x,
        Node::Leaf(_) => {}
        Node::Split { a, b, .. } => {
            swap_leaves(a, x, y);
            swap_leaves(b, x, y);
        }
    }
}

impl Layout {
    /// A layout with a single pane, which has the focus.
    pub fn new(pane: PaneId) -> Self {
        Self {
            root: Node::Leaf(pane),
            focused: pane,
        }
    }

    /// The pane that has the keyboard.
    pub fn focused(&self) -> PaneId {
        self.focused
    }

    /// Every pane, in reading order (left to right, top to bottom).
    pub fn panes(&self) -> Vec<PaneId> {
        self.rects(Rect::default())
            .into_iter()
            .map(|(p, _)| p)
            .collect()
    }

    /// Give the focus to `pane`. Returns false when there is no such pane.
    pub fn focus(&mut self, pane: PaneId) -> bool {
        let exists = contains(&self.root, pane);
        if exists {
            self.focused = pane;
        }
        exists
    }

    /// Split the focused pane in two and focus the new one, which goes right
    /// or below. Returns false, changing nothing, when `new_pane` already
    /// exists or either half would be smaller than the minimum in `area`.
    pub fn split(&mut self, axis: Axis, new_pane: PaneId, area: Rect) -> bool {
        if contains(&self.root, new_pane) {
            return false;
        }
        let Some((_, current)) = self
            .rects(area)
            .into_iter()
            .find(|(p, _)| *p == self.focused)
        else {
            return false;
        };
        let fits = match axis {
            Axis::SideBySide => current.cols > 2 * MIN_COLS,
            Axis::Stacked => current.rows > 2 * MIN_ROWS,
        };
        if !fits || split_leaf(&mut self.root, self.focused, axis, new_pane, false).is_none() {
            return false;
        }
        self.focused = new_pane;
        true
    }

    /// Turn the split that holds the focused pane from side by side into
    /// stacked, or back; both halves keep their contents and order. Returns
    /// false, changing nothing, when the pane is alone or the halves would be
    /// smaller than the minimum in `area`.
    pub fn toggle_split(&mut self, area: Rect) -> bool {
        flip_parent(&mut self.root, area, self.focused) == Some(true)
    }

    /// Move `pane` next to `onto`, on the side `zone` names, or make the two
    /// trade places for [`Zone::Center`]. The moved pane takes the focus.
    /// Returns false, changing nothing, when either pane is missing, they are
    /// the same, or the space beside `onto` is too small to share.
    pub fn move_pane(&mut self, pane: PaneId, onto: PaneId, zone: Zone, area: Rect) -> bool {
        if pane == onto || !contains(&self.root, pane) || !contains(&self.root, onto) {
            return false;
        }
        let Zone::Edge(side) = zone else {
            swap_leaves(&mut self.root, pane, onto);
            self.focused = pane;
            return true;
        };
        let backup = self.root.clone();
        let placeholder = Node::Leaf(pane);
        let Some(rest) = remove(std::mem::replace(&mut self.root, placeholder), pane) else {
            self.root = backup;
            return false;
        };
        self.root = rest;
        let (axis, before) = match side {
            Direction::Left => (Axis::SideBySide, true),
            Direction::Right => (Axis::SideBySide, false),
            Direction::Up => (Axis::Stacked, true),
            Direction::Down => (Axis::Stacked, false),
        };
        let fits = self
            .rects(area)
            .into_iter()
            .find(|(p, _)| *p == onto)
            .is_some_and(|(_, r)| match axis {
                Axis::SideBySide => r.cols > 2 * MIN_COLS,
                Axis::Stacked => r.rows > 2 * MIN_ROWS,
            });
        if !fits || split_leaf(&mut self.root, onto, axis, pane, before).is_none() {
            self.root = backup;
            return false;
        }
        self.focused = pane;
        true
    }

    /// Remove `pane`; its sibling takes the space. Returns false, changing
    /// nothing, when `pane` is the only pane or does not exist. When the
    /// focused pane is removed, focus moves to its sibling.
    pub fn close(&mut self, pane: PaneId) -> bool {
        if !contains(&self.root, pane) || matches!(self.root, Node::Leaf(_)) {
            return false;
        }
        let successor = sibling_of(&self.root, pane);
        let placeholder = Node::Leaf(self.focused);
        let root = std::mem::replace(&mut self.root, placeholder);
        match remove(root, pane) {
            Some(root) => self.root = root,
            None => return false,
        }
        if self.focused == pane {
            if let Some(next) = successor {
                self.focused = next;
            }
        }
        true
    }

    /// Where every pane goes inside `area`.
    pub fn rects(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        let (mut rects, mut dividers) = (Vec::new(), Vec::new());
        collect(&self.root, area, &mut rects, &mut dividers);
        rects
    }

    /// The lines between panes inside `area`.
    pub fn dividers(&self, area: Rect) -> Vec<Divider> {
        let (mut rects, mut dividers) = (Vec::new(), Vec::new());
        collect(&self.root, area, &mut rects, &mut dividers);
        dividers
    }

    /// Move the focus to the neighbouring pane in `dir`. When several panes
    /// border the focused one, the pane facing its centre wins and ties go to
    /// the earlier pane. Returns false when there is no neighbour.
    pub fn focus_direction(&mut self, dir: Direction, area: Rect) -> bool {
        let rects = self.rects(area);
        let Some(&(_, from)) = rects.iter().find(|(p, _)| *p == self.focused) else {
            return false;
        };
        let (centre_col, centre_row) = (from.col + from.cols / 2, from.row + from.rows / 2);
        // `gap` is the distance from the focused pane; `miss` how far the
        // candidate lies from the focused pane's centre across the other axis.
        let best = rects
            .iter()
            .filter(|(p, _)| *p != self.focused)
            .filter_map(|&(p, to)| {
                let (gap, overlaps, miss) = match dir {
                    Direction::Right => (
                        to.col.checked_sub(from.right())?,
                        to.row < from.bottom() && from.row < to.bottom(),
                        distance(centre_row, to.row, to.bottom()),
                    ),
                    Direction::Left => (
                        from.col.checked_sub(to.right())?,
                        to.row < from.bottom() && from.row < to.bottom(),
                        distance(centre_row, to.row, to.bottom()),
                    ),
                    Direction::Down => (
                        to.row.checked_sub(from.bottom())?,
                        to.col < from.right() && from.col < to.right(),
                        distance(centre_col, to.col, to.right()),
                    ),
                    Direction::Up => (
                        from.row.checked_sub(to.bottom())?,
                        to.col < from.right() && from.col < to.right(),
                        distance(centre_col, to.col, to.right()),
                    ),
                };
                overlaps.then_some((gap, miss, p))
            })
            .min_by_key(|&(gap, miss, _)| (gap, miss));
        match best {
            Some((_, _, pane)) => {
                self.focused = pane;
                true
            }
            None => false,
        }
    }

    /// Move the divider nearest to the focused pane (on the axis of `dir`)
    /// by `cells` towards `dir`. Returns false when nothing moved.
    /// Drag the divider that sits at `divider` to column or row `to`. Returns
    /// the divider's new place, or `None` when there is no divider there.
    pub fn drag_divider(&mut self, area: Rect, divider: Rect, to: u16) -> Option<Rect> {
        drag(&mut self.root, area, divider, to)
    }

    pub fn resize_focused(&mut self, dir: Direction, cells: u16, area: Rect) -> bool {
        let before = self.rects(area);
        let (axis, delta) = match dir {
            Direction::Right => (Axis::SideBySide, i32::from(cells)),
            Direction::Left => (Axis::SideBySide, -i32::from(cells)),
            Direction::Down => (Axis::Stacked, i32::from(cells)),
            Direction::Up => (Axis::Stacked, -i32::from(cells)),
        };
        resize(&mut self.root, area, self.focused, axis, delta);
        self.rects(area) != before
    }
}

/// How far `point` lies outside `start..end` (zero inside).
fn distance(point: u16, start: u16, end: u16) -> u16 {
    if point < start {
        start - point
    } else if point >= end {
        point - end + 1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn area(cols: u16, rows: u16) -> Rect {
        Rect {
            col: 0,
            row: 0,
            cols,
            rows,
        }
    }
    const fn r(col: u16, row: u16, cols: u16, rows: u16) -> Rect {
        Rect {
            col,
            row,
            cols,
            rows,
        }
    }
    fn rect_of(layout: &Layout, a: Rect, pane: PaneId) -> Rect {
        layout
            .rects(a)
            .into_iter()
            .find(|(p, _)| *p == pane)
            .unwrap()
            .1
    }

    /// Pane 1 on the left; panes 2 (top) and 3 (bottom) on the right.
    fn three_panes(a: Rect) -> Layout {
        let mut l = Layout::new(1);
        assert!(l.split(Axis::SideBySide, 2, a));
        assert!(l.split(Axis::Stacked, 3, a));
        l
    }

    #[test]
    fn a_new_layout_is_one_focused_pane_filling_the_area() {
        let l = Layout::new(7);
        assert_eq!(l.focused(), 7);
        assert_eq!(l.panes(), vec![7]);
        assert_eq!(l.rects(area(80, 24)), vec![(7, area(80, 24))]);
        assert!(l.dividers(area(80, 24)).is_empty());
    }

    #[test]
    fn splitting_side_by_side_leaves_a_one_column_divider() {
        let mut l = Layout::new(1);
        assert!(l.split(Axis::SideBySide, 2, area(81, 24)));
        assert_eq!(l.focused(), 2, "the new pane takes the focus");
        assert_eq!(l.panes(), vec![1, 2]);
        assert_eq!(
            l.rects(area(81, 24)),
            vec![(1, r(0, 0, 40, 24)), (2, r(41, 0, 40, 24))]
        );
        assert_eq!(
            l.dividers(area(81, 24)),
            vec![Divider {
                axis: Axis::SideBySide,
                rect: r(40, 0, 1, 24)
            }]
        );
    }

    #[test]
    fn splitting_stacked_leaves_a_one_row_divider() {
        let mut l = Layout::new(1);
        assert!(l.split(Axis::Stacked, 2, area(80, 25)));
        assert_eq!(
            l.rects(area(80, 25)),
            vec![(1, r(0, 0, 80, 12)), (2, r(0, 13, 80, 12))]
        );
        assert_eq!(
            l.dividers(area(80, 25)),
            vec![Divider {
                axis: Axis::Stacked,
                rect: r(0, 12, 80, 1)
            }]
        );
    }

    #[test]
    fn the_rectangles_are_inside_the_area_and_never_overlap() {
        let a = r(0, 1, 101, 40);
        let mut l = three_panes(a);
        assert!(l.split(Axis::SideBySide, 4, a));
        let rects = l.rects(a);
        let cells: u32 = rects
            .iter()
            .map(|(_, x)| x.cols as u32 * x.rows as u32)
            .sum();
        let lines: u32 = l
            .dividers(a)
            .iter()
            .map(|d| d.rect.cols as u32 * d.rect.rows as u32)
            .sum();
        assert_eq!(
            cells + lines,
            101 * 40,
            "panes and dividers tile the area exactly"
        );
        for (_, x) in &rects {
            assert!(
                x.col + x.cols <= a.col + a.cols
                    && x.row >= a.row
                    && x.row + x.rows <= a.row + a.rows
            );
        }
    }

    #[test]
    fn a_split_that_would_make_a_pane_too_small_is_refused_and_changes_nothing() {
        let mut l = Layout::new(1);
        assert!(!l.split(Axis::SideBySide, 2, area(2 * MIN_COLS, 24)));
        assert!(!l.split(Axis::Stacked, 2, area(80, 2 * MIN_ROWS)));
        assert_eq!(l.panes(), vec![1]);
        assert_eq!(l.focused(), 1);
        assert!(l.split(Axis::SideBySide, 2, area(2 * MIN_COLS + 1, 24)));
        assert!(
            !l.split(Axis::Stacked, 2, area(80, 24)),
            "an existing id is refused"
        );
    }

    #[test]
    fn toggling_turns_the_split_of_the_focused_pane_and_keeps_the_order() {
        let a = area(81, 25);
        let mut l = Layout::new(1);
        assert!(!l.toggle_split(a), "a lone pane has no split");
        assert!(l.split(Axis::SideBySide, 2, a));
        assert!(l.toggle_split(a));
        assert_eq!(l.panes(), vec![1, 2]);
        assert_eq!(l.dividers(a)[0].axis, Axis::Stacked);
        assert_eq!(
            rect_of(&l, a, 1).col,
            rect_of(&l, a, 2).col,
            "now one above the other"
        );
        assert!(rect_of(&l, a, 1).row < rect_of(&l, a, 2).row);
        assert!(l.toggle_split(a));
        assert_eq!(l.dividers(a)[0].axis, Axis::SideBySide);
    }

    #[test]
    fn toggling_only_turns_the_split_that_holds_the_focused_pane() {
        let a = area(81, 25);
        let mut l = three_panes(a);
        // Pane 3 shares a stacked split with pane 2; pane 1 sits beside them.
        assert!(l.toggle_split(a));
        let axes: Vec<Axis> = l.dividers(a).iter().map(|d| d.axis).collect();
        assert_eq!(axes, vec![Axis::SideBySide, Axis::SideBySide]);
    }

    #[test]
    fn a_toggle_that_would_make_a_pane_too_small_is_refused() {
        let mut l = Layout::new(1);
        let wide = area(80, 2 * MIN_ROWS);
        assert!(l.split(Axis::SideBySide, 2, wide));
        assert!(!l.toggle_split(wide));
        assert_eq!(l.dividers(wide)[0].axis, Axis::SideBySide);
    }

    #[test]
    fn panes_in_a_row_of_splits_get_the_same_space() {
        let a = area(100, 40);
        let mut l = Layout::new(1);
        assert!(l.split(Axis::SideBySide, 2, a));
        assert!(l.split(Axis::SideBySide, 3, a));
        let widths: Vec<u16> = [1, 2, 3].iter().map(|p| rect_of(&l, a, *p).cols).collect();
        assert!(
            widths.iter().all(|w| (32..=33).contains(w)),
            "a third of the width each: {widths:?}"
        );
        let mut l = Layout::new(1);
        assert!(l.split(Axis::Stacked, 2, a));
        assert!(l.split(Axis::Stacked, 3, a));
        let heights: Vec<u16> = [1, 2, 3].iter().map(|p| rect_of(&l, a, *p).rows).collect();
        assert!(
            heights.iter().all(|h| (12..=13).contains(h)),
            "a third of the height each: {heights:?}"
        );
    }

    #[test]
    fn splitting_the_other_way_leaves_the_row_alone() {
        let a = area(101, 40);
        let mut l = Layout::new(1);
        assert!(l.split(Axis::SideBySide, 2, a));
        let before = rect_of(&l, a, 1);
        assert!(l.split(Axis::Stacked, 3, a));
        assert_eq!(rect_of(&l, a, 1), before);
    }

    #[test]
    fn a_drop_on_the_middle_swaps_and_on_a_side_goes_beside() {
        let r = r(0, 0, 40, 20);
        assert_eq!(zone_at(r, 20, 10), Zone::Center);
        assert_eq!(zone_at(r, 1, 10), Zone::Edge(Direction::Left));
        assert_eq!(zone_at(r, 38, 10), Zone::Edge(Direction::Right));
        assert_eq!(zone_at(r, 20, 0), Zone::Edge(Direction::Up));
        assert_eq!(zone_at(r, 20, 19), Zone::Edge(Direction::Down));
        assert_eq!(
            zone_rect(r, Zone::Edge(Direction::Left)),
            self::r(0, 0, 20, 20)
        );
        assert_eq!(
            zone_rect(r, Zone::Edge(Direction::Down)),
            self::r(0, 10, 40, 10)
        );
        assert_eq!(zone_rect(r, Zone::Center), r);
    }

    #[test]
    fn moving_a_pane_beside_another_puts_it_on_that_side_and_focuses_it() {
        let a = area(81, 25);
        let mut l = three_panes(a); // 1 | (2 over 3)
        assert!(l.move_pane(3, 1, Zone::Edge(Direction::Left), a));
        assert_eq!(l.focused(), 3);
        assert_eq!(l.panes(), vec![3, 1, 2]);
        assert!(rect_of(&l, a, 3).col < rect_of(&l, a, 1).col);
        assert_eq!(
            rect_of(&l, a, 2).rows,
            25,
            "the pane left alone fills its column"
        );
        assert!(l.move_pane(3, 2, Zone::Edge(Direction::Up), a));
        assert_eq!(rect_of(&l, a, 3).col, rect_of(&l, a, 2).col);
        assert!(rect_of(&l, a, 3).row < rect_of(&l, a, 2).row);
    }

    #[test]
    fn moving_onto_the_middle_trades_places() {
        let a = area(81, 25);
        let mut l = three_panes(a);
        let (one, two) = (rect_of(&l, a, 1), rect_of(&l, a, 2));
        assert!(l.move_pane(1, 2, Zone::Center, a));
        assert_eq!(rect_of(&l, a, 1), two);
        assert_eq!(rect_of(&l, a, 2), one);
    }

    #[test]
    fn a_move_that_cannot_happen_changes_nothing() {
        let a = area(81, 25);
        let mut l = three_panes(a);
        let before = l.rects(a);
        assert!(!l.move_pane(1, 1, Zone::Center, a), "onto itself");
        assert!(
            !l.move_pane(1, 9, Zone::Center, a),
            "a pane that is not there"
        );
        assert!(!l.move_pane(9, 1, Zone::Edge(Direction::Left), a));
        let tight = area(2 * MIN_COLS, 25);
        let mut l = Layout::new(1);
        assert!(l.split(Axis::Stacked, 2, tight));
        assert!(l.split(Axis::Stacked, 3, tight));
        let before_tight = l.rects(tight);
        assert!(!l.move_pane(1, 2, Zone::Edge(Direction::Right), tight));
        assert_eq!(l.rects(tight), before_tight);
        assert_eq!(before, three_panes(a).rects(a));
    }

    #[test]
    fn splitting_again_divides_only_the_focused_pane() {
        let a = area(81, 25);
        let l = three_panes(a);
        assert_eq!(l.focused(), 3);
        assert_eq!(l.panes(), vec![1, 2, 3]);
        assert_eq!(rect_of(&l, a, 1), r(0, 0, 40, 25));
        assert_eq!(rect_of(&l, a, 2), r(41, 0, 40, 12));
        assert_eq!(rect_of(&l, a, 3), r(41, 13, 40, 12));
    }

    #[test]
    fn closing_the_only_pane_is_refused() {
        let mut l = Layout::new(1);
        assert!(!l.close(1));
        assert_eq!(l.panes(), vec![1]);
        assert!(!l.close(99), "an unknown pane is refused");
    }

    #[test]
    fn closing_the_focused_pane_focuses_its_sibling_and_the_sibling_takes_the_space() {
        let a = area(81, 25);
        let mut l = three_panes(a);
        assert!(l.close(3));
        assert_eq!(l.focused(), 2);
        assert_eq!(l.panes(), vec![1, 2]);
        assert_eq!(rect_of(&l, a, 2), r(41, 0, 40, 25));
    }

    #[test]
    fn closing_another_pane_keeps_the_focus() {
        let a = area(81, 25);
        let mut l = three_panes(a);
        assert!(l.close(1));
        assert_eq!(l.focused(), 3);
        assert_eq!(rect_of(&l, a, 2), r(0, 0, 81, 12));
        assert_eq!(rect_of(&l, a, 3), r(0, 13, 81, 12));
    }

    #[test]
    fn focus_goes_to_a_pane_that_exists_only() {
        let mut l = three_panes(area(81, 25));
        assert!(l.focus(1));
        assert_eq!(l.focused(), 1);
        assert!(!l.focus(42));
        assert_eq!(l.focused(), 1);
    }

    #[test]
    fn focus_moves_to_the_neighbour_in_that_direction() {
        let a = area(81, 25);
        let mut l = three_panes(a);
        assert!(l.focus_direction(Direction::Up, a));
        assert_eq!(l.focused(), 2);
        assert!(
            !l.focus_direction(Direction::Up, a),
            "nothing above the top pane"
        );
        assert!(l.focus_direction(Direction::Down, a));
        assert_eq!(l.focused(), 3);
        assert!(l.focus_direction(Direction::Left, a));
        assert_eq!(l.focused(), 1);
        assert!(
            !l.focus_direction(Direction::Left, a),
            "nothing left of the left pane"
        );
        assert!(!l.focus_direction(Direction::Down, a));
    }

    #[test]
    fn with_several_neighbours_the_pane_facing_the_centre_wins_and_ties_go_to_the_earlier_one() {
        let a = area(81, 25);
        let mut l = three_panes(a);
        assert!(l.focus(1));
        // The left pane's centre row is 12, which is the divider: both
        // neighbours are one row away, so the earlier pane (2) wins.
        assert!(l.focus_direction(Direction::Right, a));
        assert_eq!(l.focused(), 2);

        let mut l = Layout::new(1);
        assert!(l.split(Axis::Stacked, 2, area(80, 41)));
        assert!(l.focus(1));
        assert!(l.split(Axis::SideBySide, 3, area(80, 41)));
        // Pane 2 is the whole bottom half; from the top-right pane (3) Down reaches it.
        assert!(l.focus_direction(Direction::Down, area(80, 41)));
        assert_eq!(l.focused(), 2);
    }

    #[test]
    fn resizing_moves_the_divider_towards_the_direction() {
        let a = area(81, 25);
        let mut l = Layout::new(1);
        assert!(l.split(Axis::SideBySide, 2, a));
        assert!(l.resize_focused(Direction::Right, 5, a));
        assert_eq!(rect_of(&l, a, 1).cols, 45);
        assert_eq!(
            rect_of(&l, a, 2),
            r(46, 0, 35, 25),
            "the focused pane shrinks when the divider moves right"
        );
        assert!(l.resize_focused(Direction::Left, 3, a));
        assert_eq!(rect_of(&l, a, 1).cols, 42);
        assert_eq!(rect_of(&l, a, 2).cols, 38);
    }

    #[test]
    fn resizing_stops_at_the_minimum_and_reports_when_nothing_moved() {
        let a = area(81, 25);
        let mut l = Layout::new(1);
        assert!(l.split(Axis::SideBySide, 2, a));
        assert!(l.resize_focused(Direction::Right, 500, a));
        assert_eq!(rect_of(&l, a, 2).cols, MIN_COLS);
        assert!(
            !l.resize_focused(Direction::Right, 1, a),
            "already at the limit"
        );
        assert!(l.resize_focused(Direction::Left, 500, a));
        assert_eq!(rect_of(&l, a, 1).cols, MIN_COLS);
    }

    #[test]
    fn resizing_uses_the_nearest_split_on_that_axis() {
        let a = area(81, 25);
        let mut l = three_panes(a); // focused: 3, bottom right
        assert!(
            l.resize_focused(Direction::Up, 2, a),
            "the stacked split on the right"
        );
        assert_eq!(rect_of(&l, a, 2).rows, 10);
        assert_eq!(rect_of(&l, a, 1).cols, 40, "the outer split did not move");
        assert!(
            l.resize_focused(Direction::Left, 4, a),
            "no side-by-side split nearer: the outer one"
        );
        assert_eq!(rect_of(&l, a, 1).cols, 36);
    }

    #[test]
    fn resizing_a_single_pane_or_across_the_wrong_axis_does_nothing() {
        let a = area(81, 25);
        let mut l = Layout::new(1);
        assert!(!l.resize_focused(Direction::Right, 3, a));
        assert!(l.split(Axis::SideBySide, 2, a));
        assert!(
            !l.resize_focused(Direction::Up, 3, a),
            "there is no stacked split"
        );
        assert_eq!(rect_of(&l, a, 1).cols, 40);
    }

    #[test]
    fn dragging_a_divider_moves_it_to_the_wanted_cell() {
        let mut l = Layout::new(1);
        let a = area(81, 25);
        assert!(l.split(Axis::SideBySide, 2, a));
        let divider = l.dividers(a)[0].rect;
        let moved = l.drag_divider(a, divider, 20).unwrap();
        assert_eq!(moved.col, 20);
        assert_eq!(l.dividers(a)[0].rect, moved);
        let rects = l.rects(a);
        assert_eq!(rects[0].1.cols, 20);
        assert_eq!(rects[1].1.col, 21);
        // The same divider can be dragged again from where it now is.
        assert_eq!(l.drag_divider(a, moved, 60).unwrap().col, 60);
    }

    #[test]
    fn a_dragged_divider_stays_within_the_minimum_sizes() {
        let mut l = Layout::new(1);
        let a = area(81, 25);
        l.split(Axis::SideBySide, 2, a);
        let divider = l.dividers(a)[0].rect;
        assert_eq!(l.drag_divider(a, divider, 0).unwrap().col, MIN_COLS);
        let divider = l.dividers(a)[0].rect;
        assert_eq!(l.drag_divider(a, divider, 80).unwrap().col, 80 - MIN_COLS);
    }

    #[test]
    fn dragging_picks_the_right_divider_among_several() {
        let mut l = Layout::new(1);
        let a = area(81, 25);
        l.split(Axis::SideBySide, 2, a);
        l.split(Axis::Stacked, 3, a);
        let dividers = l.dividers(a);
        let stacked = dividers
            .iter()
            .find(|d| d.axis == Axis::Stacked)
            .unwrap()
            .rect;
        let side = dividers
            .iter()
            .find(|d| d.axis == Axis::SideBySide)
            .unwrap()
            .rect;
        let moved = l.drag_divider(a, stacked, 6).unwrap();
        assert_eq!(moved.row, 6);
        let after = l.dividers(a);
        assert_eq!(
            after
                .iter()
                .find(|d| d.axis == Axis::SideBySide)
                .unwrap()
                .rect,
            side,
            "the other divider did not move"
        );
    }

    #[test]
    fn dragging_where_there_is_no_divider_does_nothing() {
        let mut l = Layout::new(1);
        let a = area(81, 25);
        l.split(Axis::SideBySide, 2, a);
        let before = l.rects(a);
        assert_eq!(l.drag_divider(a, r(5, 5, 1, 1), 30), None);
        assert_eq!(l.rects(a), before);
    }
}
