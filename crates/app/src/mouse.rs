//! Mouse handling for the window: tabs, panes, dividers, the wheel, text
//! selection and reporting to programs. The rules live in `pointer` and in
//! `myterm_core::mouse`; this is the glue to the application state.

use std::time::{Duration, Instant};

use myterm_core::layout::{zone_at, zone_rect, Axis, PaneId, Rect, Zone};
use myterm_core::mouse::{encode, Button, MouseEvent, MouseKind};
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::event_loop::ActiveEventLoop;
use winit::window::CursorIcon;

use crate::pointer::{self, Clicks, Hit, Wheel};
use crate::renderer::{offset_for, thumb, BAR_GRAB};
use crate::App;

/// Time between scroll steps while a selection drag is held outside its pane.
const AUTOSCROLL_STEP: Duration = Duration::from_millis(50);

/// Most reports one turn of the wheel sends to a program.
const MAX_WHEEL_REPORTS: u32 = 10;

/// What a pressed button is doing until it is released.
#[derive(Debug, Default, Clone, Copy)]
pub enum Grab {
    #[default]
    None,
    /// Dragging out a text selection in this pane.
    Selecting { pane: PaneId, rect: Rect },
    /// The program in this pane is receiving the drag.
    Reporting {
        pane: PaneId,
        rect: Rect,
        button: Button,
    },
    /// Moving a divider; `rect` is where it is now.
    Divider { rect: Rect, axis: Axis },
    /// Dragging the scroll bar of this pane; `grip` is how far below the top
    /// of the thumb the pointer holds it, in pixels.
    ScrollBar { pane: PaneId, rect: Rect, grip: f32 },
    /// Dragging a tab to another place in the bar: where it is now, and where
    /// it was picked up.
    Tab { index: usize, origin: usize },
    /// Carrying a pane by its header: where it would land if dropped now, as
    /// the pane under the pointer, its place and the zone of it.
    Pane {
        pane: PaneId,
        drop: Option<(PaneId, Rect, Zone)>,
    },
}

#[derive(Debug, Default)]
pub struct PointerState {
    /// Last pointer position in pixels.
    position: (f64, f64),
    /// The cell under it, `None` outside the window.
    cell: Option<(u16, u16)>,
    grab: Grab,
    clicks: Clicks,
    wheel: Wheel,
    /// Last cell reported to a program, so motion inside one cell is silent.
    reported: Option<(u16, u16)>,
    /// When a selection drag last scrolled its pane past the pane's edge.
    scrolled_at: Option<Instant>,
    /// The pointer shape last given to the window.
    icon: CursorIcon,
}

/// The shape of the pointer: an open hand over something that can be picked
/// up, a closed one while carrying it.
pub fn cursor_icon(grab: Grab, over: Hit) -> CursorIcon {
    match grab {
        Grab::Pane { .. } | Grab::Tab { .. } => CursorIcon::Grabbing,
        Grab::None => match over {
            Hit::PaneHeader(..) | Hit::Tab(_) => CursorIcon::Grab,
            _ => CursorIcon::Default,
        },
        _ => CursorIcon::Default,
    }
}

/// What is still held after `button` goes up: a drag ends with the button that
/// started it, and releasing some other button leaves it going.
pub fn after_release(grab: Grab, button: Button) -> Grab {
    match grab {
        Grab::Reporting { button: held, .. } if held != button => grab,
        Grab::Selecting { .. }
        | Grab::Divider { .. }
        | Grab::ScrollBar { .. }
        | Grab::Tab { .. }
        | Grab::Pane { .. }
            if button != Button::Left =>
        {
            grab
        }
        _ => Grab::None,
    }
}

fn mapped(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        MouseButton::Right => Some(Button::Right),
        _ => None,
    }
}

impl App {
    /// True while a full-window screen has the input.
    fn overlay_open(&self) -> bool {
        self.welcome
            || self.help
            || self.picker.is_some()
            || self.setup.is_some()
            || self.update.is_some()
    }

    /// The position of the tab being dragged, once it has left its place.
    pub fn dragged_tab(&self) -> Option<usize> {
        match self.pointer.grab {
            Grab::Tab { index, origin } if index != origin => Some(index),
            _ => None,
        }
    }

    /// The pane being carried by its header.
    pub fn dragged_pane(&self) -> Option<PaneId> {
        match self.pointer.grab {
            Grab::Pane { pane, .. } => Some(pane),
            _ => None,
        }
    }

    /// The cells a carried pane would fill if dropped now.
    pub fn drop_preview(&self) -> Option<Rect> {
        match self.pointer.grab {
            Grab::Pane {
                drop: Some((_, rect, zone)),
                ..
            } => Some(zone_rect(rect, zone)),
            _ => None,
        }
    }

    fn cell_metrics(&self) -> Option<((f32, f32), (u16, u16))> {
        let renderer = self.renderer.as_ref()?;
        Some((renderer.cell_size(), self.cells()?))
    }

    /// The text cell of `rect` under the pointer, clamped into the pane.
    fn local_of(&self, rect: Rect) -> (usize, usize) {
        let cell = self.cell_metrics().map_or((0.0, 0.0), |(size, _)| size);
        pointer::local(rect, self.pointer.position, cell)
    }

    /// What is under `cell` in the active tab.
    fn hit_at(&self, cell: (u16, u16)) -> Hit {
        let Some(area) = self.pane_area() else {
            return Hit::Nothing;
        };
        if self.tabs.is_empty() {
            return Hit::Nothing;
        }
        let cols = self.cells().map_or(0, |(cols, _)| usize::from(cols));
        let spans = Some(crate::chrome::tab_spans(
            cols,
            &self.tab_labels(),
            self.tabs.active_index(),
        ));
        let layout = self.tabs.active_layout();
        pointer::hit(
            cell,
            spans.as_deref(),
            &layout.rects(area),
            &layout.dividers(area),
        )
    }

    fn mouse_event(&self, kind: MouseKind, local: (usize, usize)) -> MouseEvent {
        MouseEvent {
            kind,
            col: local.0,
            row: local.1,
            shift: self.modifiers.shift_key(),
            alt: self.modifiers.alt_key(),
            ctrl: self.modifiers.control_key(),
        }
    }

    /// Send `kind` at `local` to the program in `pane`, if it asked for it.
    fn report(&mut self, pane: PaneId, kind: MouseKind, local: (usize, usize)) {
        let event = self.mouse_event(kind, local);
        let Some(terminal) = self.sessions.get_mut(&pane) else {
            return;
        };
        if let Some(bytes) = encode(&event, &terminal.mouse_modes()) {
            terminal.write(&bytes);
        }
    }

    pub fn on_cursor_moved(&mut self, x: f64, y: f64) {
        self.move_pointer(x, y);
        self.update_cursor_icon();
    }

    /// Give the window the pointer shape that fits what is under it.
    fn update_cursor_icon(&mut self) {
        let over = match self.pointer.cell {
            // The cog and the `+` are buttons, not tabs to carry.
            Some(cell) if !self.overlay_open() => match self.hit_at(cell) {
                Hit::Tab(index) if index >= self.tabs.len() => Hit::Nothing,
                hit => hit,
            },
            _ => Hit::Nothing,
        };
        let grab = if self.overlay_open() {
            Grab::None
        } else {
            self.pointer.grab
        };
        let icon = cursor_icon(grab, over);
        if icon != self.pointer.icon {
            self.pointer.icon = icon;
            if let Some(window) = &self.window {
                window.set_cursor(icon);
            }
        }
    }

    fn move_pointer(&mut self, x: f64, y: f64) {
        let Some((cell_size, size)) = self.cell_metrics() else {
            return;
        };
        // Positions count from the first cell, inside the margin.
        let x = x - self
            .renderer
            .as_ref()
            .map_or(0.0, |r| f64::from(r.padding()));
        self.pointer.position = (x, y);
        let outside = pointer::cell_at(x, y, cell_size, size);
        self.pointer.cell = outside;
        if self.overlay_open() {
            return;
        }
        // While a button is held the pointer keeps acting at the window's edge.
        let cell = outside.unwrap_or_else(|| pointer::clamped_cell(x, y, cell_size, size));
        match self.pointer.grab {
            Grab::Selecting { pane, rect } => {
                let (col, row) = self.local_of(rect);
                if let Some(terminal) = self.sessions.get(&pane) {
                    terminal.extend_selection(row, col);
                }
                self.request_redraw();
            }
            Grab::Reporting { pane, rect, button } => {
                if self.pointer.reported != Some(cell) {
                    self.pointer.reported = Some(cell);
                    let local = self.local_of(rect);
                    self.report(pane, MouseKind::Motion(Some(button)), local);
                }
            }
            Grab::Divider { rect, axis } => {
                let Some(area) = self.pane_area() else {
                    return;
                };
                let to = match axis {
                    Axis::SideBySide => cell.0,
                    Axis::Stacked => cell.1,
                };
                if let Some(moved) = self.tabs.drag_divider(rect, to, area) {
                    if moved != rect {
                        self.pointer.grab = Grab::Divider { rect: moved, axis };
                        self.relayout();
                    }
                }
            }
            Grab::ScrollBar { pane, rect, grip } => self.drag_bar(pane, rect, grip),
            Grab::Tab { index, origin } => {
                // The pointer may wander below the bar: only its column counts.
                // The close button is part of the tab it closes.
                let (Hit::Tab(over) | Hit::TabClose(over)) = self.hit_at((cell.0, 0)) else {
                    return;
                };
                if over < self.tabs.len() && over != index && self.tabs.move_tab(index, over) {
                    self.pointer.grab = Grab::Tab {
                        index: over,
                        origin,
                    };
                    self.request_redraw();
                }
            }
            Grab::Pane { pane, drop } => {
                let over = match self.hit_at(cell) {
                    Hit::Pane(id, rect) | Hit::PaneHeader(id, rect) => Some((id, rect)),
                    _ => None,
                };
                let now = over
                    .filter(|(id, _)| *id != pane)
                    .map(|(id, rect)| (id, rect, zone_at(rect, cell.0, cell.1)));
                if now != drop {
                    self.pointer.grab = Grab::Pane { pane, drop: now };
                    self.request_redraw();
                }
            }
            Grab::None => {
                let Some(cell) = outside else { return };
                if let Hit::Pane(pane, rect) = self.hit_at(cell) {
                    self.hover_bar(pane, rect);
                }
                if self.pointer.reported == Some(cell) || self.modifiers.shift_key() {
                    return;
                }
                if let Hit::Pane(pane, rect) = self.hit_at(cell) {
                    self.pointer.reported = Some(cell);
                    let local = self.local_of(rect);
                    self.report(pane, MouseKind::Motion(None), local);
                }
            }
        }
    }

    pub fn on_mouse_button(
        &mut self,
        event_loop: &ActiveEventLoop,
        state: ElementState,
        button: MouseButton,
    ) {
        if self.overlay_open() {
            // A screen opened mid-drag would swallow the release and leave the
            // drag going once it closes.
            if state == ElementState::Released {
                self.pointer.grab = Grab::None;
            }
            self.update_cursor_icon();
            return;
        }
        let Some(mapped) = mapped(button) else {
            return;
        };
        match state {
            ElementState::Pressed => self.on_press(event_loop, mapped),
            ElementState::Released => self.on_release(mapped),
        }
        self.update_cursor_icon();
    }

    fn on_press(&mut self, event_loop: &ActiveEventLoop, button: Button) {
        let Some(cell) = self.pointer.cell else {
            return;
        };
        match self.hit_at(cell) {
            Hit::Tab(crate::chrome::SETTINGS_BUTTON) => {
                if button == Button::Left {
                    self.open_settings(event_loop);
                }
            }
            Hit::Tab(index) if index >= self.tabs.len() => {
                // The `+` after the last tab.
                if button == Button::Left {
                    self.new_tab();
                }
            }
            Hit::TabClose(index) => {
                if button == Button::Left {
                    self.close_tab(event_loop, index);
                }
            }
            Hit::Tab(index) => {
                if button == Button::Left {
                    if self.tabs.select(index) {
                        self.relayout();
                    }
                    self.pointer.grab = Grab::Tab {
                        index,
                        origin: index,
                    };
                }
            }
            Hit::Divider(rect, axis) => {
                if button == Button::Left {
                    self.pointer.grab = Grab::Divider { rect, axis };
                }
            }
            Hit::PaneClose(pane) => {
                if button == Button::Left {
                    self.close_pane(event_loop, pane, true);
                }
            }
            Hit::PaneHeader(pane, _) => {
                if button == Button::Left {
                    if self.tabs.focused() != Some(pane) {
                        self.tabs.focus_pane(pane);
                    }
                    self.pointer.grab = Grab::Pane { pane, drop: None };
                    self.request_redraw();
                }
            }
            Hit::Pane(pane, rect) => {
                if button == Button::Left && self.grab_bar(pane, rect) {
                    return;
                }
                self.press_in_pane(pane, rect, cell, button);
            }
            Hit::Nothing => {}
        }
    }

    /// The right-edge strip of `rect` as pixels `(left, right)`, where the
    /// pointer grabs the scroll bar.
    fn bar_strip(&self, rect: Rect) -> Option<(f64, f64)> {
        let ((width, _), _) = self.cell_metrics()?;
        let right =
            f64::from(rect.col + rect.cols - pointer::INSET_COLS.min(rect.cols)) * f64::from(width);
        Some((right - f64::from(BAR_GRAB), right))
    }

    /// Whether the pointer is over `pane`'s scroll bar strip, with the pane's
    /// history to scroll.
    fn over_bar(&self, pane: PaneId, rect: Rect) -> bool {
        let Some((left, _)) = self.bar_strip(rect) else {
            return false;
        };
        self.pointer.position.0 >= left
            && self
                .sessions
                .get(&pane)
                .is_some_and(|t| t.scroll_state().is_some())
    }

    /// Keep the bar showing while the pointer rests over its strip, so there
    /// is something to see before pressing.
    fn hover_bar(&mut self, pane: PaneId, rect: Rect) {
        if self.over_bar(pane, rect) {
            if let Some(terminal) = self.sessions.get(&pane) {
                terminal.show_bar();
            }
            self.bar_until = Some(Instant::now() + crate::terminal::BAR_SHOWN);
            self.request_redraw();
        }
    }

    /// Start dragging `pane`'s scroll bar when the press is on its strip: on
    /// the thumb it keeps its place under the pointer, elsewhere it jumps
    /// there. Returns whether the press was taken.
    fn grab_bar(&mut self, pane: PaneId, rect: Rect) -> bool {
        if !self.over_bar(pane, rect) {
            return false;
        }
        let Some(((_, height), _)) = self.cell_metrics() else {
            return false;
        };
        let Some(bar) = self.sessions.get(&pane).and_then(|t| t.scroll_state()) else {
            return false;
        };
        let rows = pointer::inner_size(rect).1;
        let track = f32::from(rows) * height;
        let at =
            self.pointer.position.1 as f32 - pointer::text_origin(rect, (0.0, height)).1 as f32;
        let grip = match thumb(bar, usize::from(rows), track) {
            Some((from, length)) if at >= from && at <= from + length => at - from,
            Some((_, length)) => length / 2.0,
            None => return false,
        };
        if self.tabs.focused() != Some(pane) && self.tabs.focus_pane(pane) {
            self.request_redraw();
        }
        self.pointer.grab = Grab::ScrollBar { pane, rect, grip };
        self.drag_bar(pane, rect, grip);
        true
    }

    /// Scroll `pane` so its thumb follows the pointer.
    fn drag_bar(&mut self, pane: PaneId, rect: Rect, grip: f32) {
        let Some(((_, height), _)) = self.cell_metrics() else {
            return;
        };
        let Some(terminal) = self.sessions.get(&pane) else {
            return;
        };
        let Some(bar) = terminal.scroll_state() else {
            return;
        };
        let rows = pointer::inner_size(rect).1;
        let track = f32::from(rows) * height;
        let top = self.pointer.position.1 as f32
            - pointer::text_origin(rect, (0.0, height)).1 as f32
            - grip;
        terminal.scroll_to(offset_for(bar.history, usize::from(rows), track, top));
        self.bar_until = Some(Instant::now() + crate::terminal::BAR_SHOWN);
        self.request_redraw();
    }

    /// While a selection drag is held above or below its pane, scroll the pane
    /// and stretch the selection to the edge row, a step at a time. Returns
    /// when the next step is due, or `None` when nothing is scrolling.
    pub fn autoscroll(&mut self, now: Instant) -> Option<Instant> {
        let Grab::Selecting { pane, rect } = self.pointer.grab else {
            return None;
        };
        let ((_, height), _) = self.cell_metrics()?;
        let lines = pointer::edge_lines(self.pointer.position.1, rect, height);
        if lines == 0 {
            return None;
        }
        let due = self
            .pointer
            .scrolled_at
            .map_or(now, |at| at + AUTOSCROLL_STEP);
        if due > now {
            return Some(due);
        }
        let (col, _) = self.local_of(rect);
        let row = if lines > 0 {
            0
        } else {
            usize::from(pointer::inner_size(rect).1).saturating_sub(1)
        };
        let terminal = self.sessions.get(&pane)?;
        terminal.scroll_lines(lines);
        terminal.extend_selection(row, col);
        self.pointer.scrolled_at = Some(now);
        self.bar_until = Some(now + crate::terminal::BAR_SHOWN);
        self.request_redraw();
        Some(now + AUTOSCROLL_STEP)
    }

    fn press_in_pane(&mut self, pane: PaneId, rect: Rect, cell: (u16, u16), button: Button) {
        if self.tabs.focused() != Some(pane) && self.tabs.focus_pane(pane) {
            self.request_redraw();
        }
        let local = self.local_of(rect);
        let Some(terminal) = self.sessions.get(&pane) else {
            return;
        };
        // Shift keeps selecting even while a program has the mouse (xterm's rule).
        if terminal.mouse_modes().active() && !self.modifiers.shift_key() {
            self.pointer.grab = Grab::Reporting { pane, rect, button };
            self.pointer.reported = Some(cell);
            self.report(pane, MouseKind::Press(button), local);
            return;
        }
        if button != Button::Left {
            return;
        }
        let clicks = self.pointer.clicks.press(Instant::now(), cell);
        terminal.begin_selection(local.1, local.0, pointer::granularity(clicks));
        self.pointer.grab = Grab::Selecting { pane, rect };
        self.request_redraw();
    }

    fn on_release(&mut self, button: Button) {
        let grab = self.pointer.grab;
        self.pointer.grab = after_release(grab, button);
        match grab {
            Grab::Reporting {
                pane,
                rect,
                button: held,
            } if held == button => {
                let local = self.local_of(rect);
                self.report(pane, MouseKind::Release(button), local);
            }
            Grab::Selecting { pane, .. } if button == Button::Left => {
                if let Some(terminal) = self.sessions.get(&pane) {
                    terminal.finish_selection();
                }
                self.request_redraw();
            }
            Grab::Pane {
                pane,
                drop: Some((onto, _, zone)),
            } if button == Button::Left => {
                if let Some(area) = self.pane_area() {
                    self.tabs.move_pane(pane, onto, zone, area);
                }
                self.relayout();
            }
            Grab::Pane { .. } if button == Button::Left => self.request_redraw(),
            _ => {}
        }
    }

    pub fn on_wheel(&mut self, delta: MouseScrollDelta) {
        if self.overlay_open() {
            return;
        }
        let Some(cell) = self.pointer.cell else {
            return;
        };
        let Hit::Pane(pane, rect) = self.hit_at(cell) else {
            return;
        };
        let cell_height = self.cell_metrics().map_or(0.0, |(size, _)| size.1);
        let lines = self.pointer.wheel.lines(delta, cell_height);
        if lines == 0 {
            return;
        }
        let Some(terminal) = self.sessions.get(&pane) else {
            return;
        };
        if terminal.mouse_modes().active() && !self.modifiers.shift_key() {
            let kind = if lines > 0 {
                MouseKind::WheelUp
            } else {
                MouseKind::WheelDown
            };
            let local = self.local_of(rect);
            for _ in 0..lines.unsigned_abs().min(MAX_WHEEL_REPORTS) {
                self.report(pane, kind, local);
            }
        } else if terminal.is_alt() {
            // A full-screen program has no history to scroll: act like the
            // arrow keys it would get from a keyboard (xterm's alternate scroll).
            let bytes = pointer::wheel_arrows(lines, terminal.modes().app_cursor_keys);
            if let Some(terminal) = self.sessions.get_mut(&pane) {
                terminal.write(&bytes);
            }
        } else {
            terminal.scroll_lines(lines);
            self.bar_until = Some(std::time::Instant::now() + crate::terminal::BAR_SHOWN);
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> Rect {
        Rect {
            col: 0,
            row: 0,
            cols: 10,
            rows: 5,
        }
    }

    #[test]
    fn the_pointer_is_an_open_hand_over_a_header_and_a_closed_one_while_carrying() {
        let header = Hit::PaneHeader(1, rect());
        let carrying = Grab::Pane {
            pane: 1,
            drop: None,
        };
        assert_eq!(cursor_icon(Grab::None, header), CursorIcon::Grab);
        assert_eq!(cursor_icon(Grab::None, Hit::Tab(0)), CursorIcon::Grab);
        assert_eq!(
            cursor_icon(Grab::None, Hit::PaneClose(1)),
            CursorIcon::Default
        );
        assert_eq!(
            cursor_icon(Grab::None, Hit::Pane(1, rect())),
            CursorIcon::Default
        );
        assert_eq!(cursor_icon(carrying, Hit::Nothing), CursorIcon::Grabbing);
        let tab = Grab::Tab {
            index: 0,
            origin: 0,
        };
        assert_eq!(cursor_icon(tab, Hit::Nothing), CursorIcon::Grabbing);
    }

    #[test]
    fn releasing_the_left_button_ends_every_left_drag() {
        let divider = Grab::Divider {
            rect: rect(),
            axis: Axis::SideBySide,
        };
        let selecting = Grab::Selecting {
            pane: 1,
            rect: rect(),
        };
        let reporting = Grab::Reporting {
            pane: 1,
            rect: rect(),
            button: Button::Left,
        };
        let carrying = Grab::Pane {
            pane: 1,
            drop: None,
        };
        for grab in [divider, selecting, reporting, carrying] {
            assert!(matches!(after_release(grab, Button::Left), Grab::None));
        }
    }

    #[test]
    fn releasing_another_button_keeps_the_drag_going() {
        let reporting = Grab::Reporting {
            pane: 1,
            rect: rect(),
            button: Button::Left,
        };
        assert!(matches!(
            after_release(reporting, Button::Right),
            Grab::Reporting { .. }
        ));
        let divider = Grab::Divider {
            rect: rect(),
            axis: Axis::Stacked,
        };
        assert!(matches!(
            after_release(divider, Button::Middle),
            Grab::Divider { .. }
        ));
        let carrying = Grab::Pane {
            pane: 1,
            drop: None,
        };
        assert!(matches!(
            after_release(carrying, Button::Right),
            Grab::Pane { .. }
        ));
        assert!(matches!(
            after_release(Grab::None, Button::Left),
            Grab::None
        ));
    }

    #[test]
    fn a_program_drag_ends_with_the_button_that_started_it() {
        let reporting = Grab::Reporting {
            pane: 1,
            rect: rect(),
            button: Button::Right,
        };
        assert!(matches!(
            after_release(reporting, Button::Right),
            Grab::None
        ));
    }
}
