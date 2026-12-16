//! Tabs: an ordered list of [`Layout`]s with one active.
//!
//! Pure bookkeeping, like [`crate::layout`]. [`Tabs`] hands out the pane ids,
//! unique across every tab, so the application can use the same id for the
//! session that runs in a pane.

use crate::layout::{Axis, Direction, Layout, PaneId, Rect, Zone};

/// What closing a pane did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// The pane went away; its tab still has other panes.
    Pane,
    /// It was the last pane of its tab, so the tab went away too.
    Tab,
    /// It was the last pane of the last tab: nothing is left.
    Last,
    /// There is no such pane; nothing changed.
    Unknown,
}

struct Tab {
    layout: Layout,
}

/// All tabs of a window.
pub struct Tabs {
    tabs: Vec<Tab>,
    active: usize,
    next_pane: PaneId,
}

impl Tabs {
    /// One tab with one pane. Returns that pane's id.
    pub fn new() -> (Self, PaneId) {
        let tabs = Self {
            tabs: vec![Tab {
                layout: Layout::new(0),
            }],
            active: 0,
            next_pane: 1,
        };
        (tabs, 0)
    }

    /// How many tabs there are (at least one until the last pane closes).
    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    /// True once the last pane has closed.
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    /// Position of the active tab, from 0.
    pub fn active_index(&self) -> usize {
        self.active
    }

    /// The layout of the active tab.
    ///
    /// # Panics
    /// When every pane has closed ([`Tabs::is_empty`]).
    pub fn active_layout(&self) -> &Layout {
        &self.tabs[self.active].layout
    }

    fn take_id(&mut self) -> PaneId {
        let id = self.next_pane;
        self.next_pane += 1;
        id
    }

    /// Open a tab with one pane right after the active one and activate it.
    /// Returns the new pane's id.
    pub fn new_tab(&mut self) -> PaneId {
        let id = self.take_id();
        let at = if self.tabs.is_empty() {
            0
        } else {
            self.active + 1
        };
        self.tabs.insert(
            at,
            Tab {
                layout: Layout::new(id),
            },
        );
        self.active = at;
        id
    }

    /// Activate the next tab, wrapping around.
    pub fn next(&mut self) {
        if !self.tabs.is_empty() {
            self.active = (self.active + 1) % self.tabs.len();
        }
    }

    /// Activate the previous tab, wrapping around.
    pub fn previous(&mut self) {
        if !self.tabs.is_empty() {
            self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
        }
    }

    /// Activate the tab at `index` (from 0). Returns false when there is none.
    pub fn select(&mut self, index: usize) -> bool {
        let exists = index < self.tabs.len();
        if exists {
            self.active = index;
        }
        exists
    }

    /// Move the tab at `from` to position `to`, shifting the ones between.
    /// The active tab stays the same tab. Returns false when either index is
    /// out of range or they are equal.
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        if from == to || from >= self.tabs.len() || to >= self.tabs.len() {
            return false;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = if self.active == from {
            to
        } else if from < self.active && self.active <= to {
            self.active - 1
        } else if to <= self.active && self.active < from {
            self.active + 1
        } else {
            self.active
        };
        true
    }

    /// Split the focused pane of the active tab inside `area` and return the
    /// new pane's id, or `None` when the pane is too small to split.
    pub fn split(&mut self, axis: Axis, area: Rect) -> Option<PaneId> {
        let id = self.next_pane;
        let tab = self.tabs.get_mut(self.active)?;
        if tab.layout.split(axis, id, area) {
            self.next_pane += 1;
            Some(id)
        } else {
            None
        }
    }

    /// Flip the split holding the focused pane of the active tab. Returns
    /// false when nothing changed.
    pub fn toggle_split(&mut self, area: Rect) -> bool {
        self.tabs
            .get_mut(self.active)
            .is_some_and(|tab| tab.layout.toggle_split(area))
    }

    /// The pane that has the keyboard in the active tab.
    pub fn focused(&self) -> Option<PaneId> {
        self.tabs.get(self.active).map(|tab| tab.layout.focused())
    }

    /// Remove `pane` from whichever tab holds it. Closing the active tab
    /// activates the tab to its left (or the first one).
    pub fn close_pane(&mut self, pane: PaneId) -> Closed {
        let Some(index) = self.tab_of(pane) else {
            return Closed::Unknown;
        };
        if self.tabs[index].layout.close(pane) {
            return Closed::Pane;
        }
        // Not removable from the layout: it is the tab's only pane.
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.active = 0;
            return Closed::Last;
        }
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            self.active = index.saturating_sub(1);
        }
        Closed::Tab
    }

    /// The panes of the tab at `index`; empty when there is no such tab.
    pub fn panes_of(&self, index: usize) -> Vec<PaneId> {
        self.tabs
            .get(index)
            .map_or_else(Vec::new, |tab| tab.layout.panes())
    }

    /// Position of the tab that holds `pane`.
    pub fn tab_of(&self, pane: PaneId) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.layout.panes().contains(&pane))
    }

    /// Every pane of every tab, in tab order.
    pub fn all_panes(&self) -> Vec<PaneId> {
        self.tabs
            .iter()
            .flat_map(|tab| tab.layout.panes())
            .collect()
    }

    /// Where every pane of every tab goes inside `area`, in tab order. Hidden
    /// tabs are included so their sessions keep the right size.
    pub fn all_rects(&self, area: Rect) -> Vec<(PaneId, Rect)> {
        self.tabs
            .iter()
            .flat_map(|tab| tab.layout.rects(area))
            .collect()
    }

    /// The pane with the focus in the tab at `index`.
    pub fn focused_in(&self, index: usize) -> Option<PaneId> {
        self.tabs.get(index).map(|tab| tab.layout.focused())
    }

    /// Give the keyboard to `pane` of the active tab. False when it is not there.
    pub fn focus_pane(&mut self, pane: PaneId) -> bool {
        self.tabs
            .get_mut(self.active)
            .is_some_and(|tab| tab.layout.focus(pane))
    }

    /// Drag a divider of the active tab; see [`Layout::drag_divider`].
    pub fn drag_divider(&mut self, divider: Rect, to: u16, area: Rect) -> Option<Rect> {
        self.tabs
            .get_mut(self.active)?
            .layout
            .drag_divider(area, divider, to)
    }

    /// Move `pane` of the active tab next to `onto`, or trade places with it;
    /// see [`Layout::move_pane`].
    pub fn move_pane(&mut self, pane: PaneId, onto: PaneId, zone: Zone, area: Rect) -> bool {
        self.tabs
            .get_mut(self.active)
            .is_some_and(|tab| tab.layout.move_pane(pane, onto, zone, area))
    }

    /// Move the focus within the active tab. Returns false when it did not move.
    pub fn focus_direction(&mut self, dir: Direction, area: Rect) -> bool {
        self.tabs
            .get_mut(self.active)
            .is_some_and(|tab| tab.layout.focus_direction(dir, area))
    }

    /// Resize the focused pane of the active tab. Returns false when nothing moved.
    pub fn resize_focused(&mut self, dir: Direction, cells: u16, area: Rect) -> bool {
        self.tabs
            .get_mut(self.active)
            .is_some_and(|tab| tab.layout.resize_focused(dir, cells, area))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        col: 0,
        row: 0,
        cols: 81,
        rows: 25,
    };

    #[test]
    fn moving_a_tab_reorders_and_the_active_tab_stays_the_same_tab() {
        let (mut t, a) = Tabs::new();
        let b = t.new_tab();
        let c = t.new_tab();
        // order a b c, active c
        let order = |t: &Tabs| (0..t.len()).map(|i| t.panes_of(i)[0]).collect::<Vec<_>>();
        assert_eq!(order(&t), vec![a, b, c]);
        assert!(t.move_tab(2, 0));
        assert_eq!(order(&t), vec![c, a, b]);
        assert_eq!(t.focused(), Some(c), "the dragged active tab stays active");
        assert!(t.move_tab(1, 2));
        assert_eq!(order(&t), vec![c, b, a]);
        assert_eq!(t.focused(), Some(c));
        assert!(t.select(1));
        assert!(t.move_tab(0, 2));
        assert_eq!(order(&t), vec![b, a, c]);
        assert_eq!(
            t.focused(),
            Some(b),
            "a tab moved past the active one keeps it"
        );
        assert!(!t.move_tab(1, 1));
        assert!(!t.move_tab(0, 9));
        assert!(!t.move_tab(9, 0));
    }

    #[test]
    fn starts_with_one_tab_and_one_focused_pane() {
        let (t, first) = Tabs::new();
        assert_eq!((t.len(), t.active_index()), (1, 0));
        assert_eq!(t.focused(), Some(first));
        assert_eq!(t.all_panes(), vec![first]);
        assert!(!t.is_empty());
    }

    #[test]
    fn a_new_tab_opens_after_the_active_one_and_activates() {
        let (mut t, a) = Tabs::new();
        let b = t.new_tab();
        assert!(select_and_new(&mut t, 0) != b, "pane ids are never reused");
        // order is now: a, (c), b  because the third tab opened after tab 0
        assert_eq!(t.len(), 3);
        assert_eq!(t.active_index(), 1);
        assert_eq!(t.tab_of(a), Some(0));
        assert_eq!(t.tab_of(b), Some(2));
    }

    fn select_and_new(t: &mut Tabs, index: usize) -> PaneId {
        assert!(t.select(index));
        t.new_tab()
    }

    #[test]
    fn next_and_previous_wrap_around() {
        let (mut t, _) = Tabs::new();
        t.new_tab();
        t.new_tab();
        assert_eq!(t.active_index(), 2);
        t.next();
        assert_eq!(t.active_index(), 0);
        t.previous();
        assert_eq!(t.active_index(), 2);
        t.previous();
        assert_eq!(t.active_index(), 1);
    }

    #[test]
    fn a_single_tab_stays_put() {
        let (mut t, _) = Tabs::new();
        t.next();
        t.previous();
        assert_eq!(t.active_index(), 0);
    }

    #[test]
    fn select_goes_to_an_existing_tab_only() {
        let (mut t, _) = Tabs::new();
        t.new_tab();
        assert!(t.select(0));
        assert_eq!(t.active_index(), 0);
        assert!(!t.select(2));
        assert_eq!(t.active_index(), 0);
    }

    #[test]
    fn splitting_adds_a_pane_to_the_active_tab_only_and_focuses_it() {
        let (mut t, a) = Tabs::new();
        let b = t.new_tab();
        assert!(t.select(0));
        let c = t.split(Axis::SideBySide, AREA).expect("fits");
        assert_eq!(t.focused(), Some(c));
        assert_eq!(t.active_layout().panes(), vec![a, c]);
        assert_eq!(t.tab_of(c), Some(0));
        assert_eq!(t.all_panes(), vec![a, c, b]);
    }

    #[test]
    fn a_split_that_does_not_fit_returns_none() {
        let (mut t, a) = Tabs::new();
        let tiny = Rect {
            cols: 8,
            rows: 24,
            ..AREA
        };
        assert_eq!(t.split(Axis::SideBySide, tiny), None);
        assert_eq!(t.all_panes(), vec![a]);
    }

    #[test]
    fn closing_one_of_several_panes_keeps_the_tab() {
        let (mut t, a) = Tabs::new();
        let b = t.split(Axis::Stacked, AREA).unwrap();
        assert_eq!(t.close_pane(b), Closed::Pane);
        assert_eq!(t.all_panes(), vec![a]);
        assert_eq!(t.focused(), Some(a));
    }

    #[test]
    fn the_panes_of_a_tab_are_listed_by_position() {
        let (mut t, a) = Tabs::new();
        let b = t.new_tab();
        assert_eq!(t.panes_of(0), vec![a]);
        assert_eq!(t.panes_of(1), vec![b]);
        assert!(t.panes_of(2).is_empty());
    }

    #[test]
    fn closing_the_only_pane_of_a_tab_removes_the_tab() {
        let (mut t, a) = Tabs::new();
        let b = t.new_tab();
        assert_eq!(t.close_pane(b), Closed::Tab);
        assert_eq!(t.len(), 1);
        assert_eq!(t.all_panes(), vec![a]);
        assert_eq!(t.active_index(), 0);
    }

    #[test]
    fn closing_the_active_tab_activates_the_one_on_its_left() {
        let (mut t, a) = Tabs::new();
        let b = t.new_tab();
        let c = t.new_tab();
        assert!(t.select(1));
        assert_eq!(t.close_pane(b), Closed::Tab);
        assert_eq!(t.active_index(), 0);
        assert_eq!(t.focused(), Some(a));
        assert_eq!(t.tab_of(c), Some(1));
        assert!(t.select(0));
        assert_eq!(t.close_pane(a), Closed::Tab);
        assert_eq!(t.active_index(), 0, "no tab on the left: the first one");
        assert_eq!(t.focused(), Some(c));
    }

    #[test]
    fn closing_a_tab_before_the_active_one_keeps_the_active_tab() {
        let (mut t, a) = Tabs::new();
        let _b = t.new_tab();
        let c = t.new_tab();
        assert_eq!(t.active_index(), 2);
        assert_eq!(t.close_pane(a), Closed::Tab);
        assert_eq!(t.active_index(), 1);
        assert_eq!(t.focused(), Some(c));
    }

    #[test]
    fn a_tab_opened_and_rolled_back_restores_the_active_tab() {
        let (mut t, a) = Tabs::new();
        let b = t.new_tab();
        assert!(t.select(0));
        let failed = t.new_tab();
        assert_eq!(t.close_pane(failed), Closed::Tab);
        assert_eq!(t.active_index(), 0);
        assert_eq!(t.focused(), Some(a));
        assert_eq!(t.tab_of(b), Some(1));
    }

    #[test]
    fn closing_the_last_pane_of_the_last_tab_empties_everything() {
        let (mut t, a) = Tabs::new();
        assert_eq!(t.close_pane(a), Closed::Last);
        assert!(t.is_empty());
        assert_eq!(t.focused(), None);
        assert!(t.all_panes().is_empty());
    }

    #[test]
    fn an_unknown_pane_changes_nothing() {
        let (mut t, a) = Tabs::new();
        assert_eq!(t.close_pane(999), Closed::Unknown);
        assert_eq!(t.all_panes(), vec![a]);
    }

    #[test]
    fn focus_and_resize_act_on_the_active_tab() {
        let (mut t, a) = Tabs::new();
        let b = t.split(Axis::SideBySide, AREA).unwrap();
        assert!(t.focus_direction(Direction::Left, AREA));
        assert_eq!(t.focused(), Some(a));
        assert!(t.resize_focused(Direction::Right, 5, AREA));
        let cols = t
            .active_layout()
            .rects(AREA)
            .iter()
            .find(|(p, _)| *p == a)
            .unwrap()
            .1
            .cols;
        assert_eq!(cols, 45);
        assert!(t.focus_direction(Direction::Right, AREA));
        assert_eq!(t.focused(), Some(b));
    }

    #[test]
    fn rects_cover_every_tab_and_each_tab_remembers_its_focus() {
        let (mut t, a) = Tabs::new();
        let b = t.split(Axis::SideBySide, AREA).unwrap();
        let c = t.new_tab();
        let rects = t.all_rects(AREA);
        let ids: Vec<PaneId> = rects.iter().map(|(p, _)| *p).collect();
        assert_eq!(ids, vec![a, b, c]);
        assert_eq!(
            rects[2].1, AREA,
            "a lone pane fills the area, hidden or not"
        );
        assert_eq!(
            t.focused_in(0),
            Some(b),
            "the split moved tab 0's focus to b"
        );
        assert_eq!(t.focused_in(1), Some(c));
        assert_eq!(t.focused_in(2), None);
    }
}
