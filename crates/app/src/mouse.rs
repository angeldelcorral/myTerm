//! Mouse handling for the window: tabs, panes, dividers, the wheel, text
//! selection and reporting to programs. The rules live in `pointer` and in
//! `myterm_core::mouse`; this is the glue to the application state.

use std::time::Instant;

use myterm_core::layout::{Axis, PaneId, Rect};
use myterm_core::mouse::{encode, Button, MouseEvent, MouseKind};
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::event_loop::ActiveEventLoop;

use crate::pointer::{self, Clicks, Hit, Wheel};
use crate::App;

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
}

/// What is still held after `button` goes up: a drag ends with the button that
/// started it, and releasing some other button leaves it going.
pub fn after_release(grab: Grab, button: Button) -> Grab {
    match grab {
        Grab::Reporting { button: held, .. } if held != button => grab,
        Grab::Selecting { .. } | Grab::Divider { .. } if button != Button::Left => grab,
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
            || self.settings.is_some()
    }

    fn cell_metrics(&self) -> Option<((f32, f32), (u16, u16))> {
        let renderer = self.renderer.as_ref()?;
        Some((renderer.cell_size(), self.cells()?))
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
                let (col, row) = pointer::local(rect, cell);
                if let Some(terminal) = self.sessions.get(&pane) {
                    terminal.extend_selection(row, col);
                }
                self.request_redraw();
            }
            Grab::Reporting { pane, rect, button } => {
                if self.pointer.reported != Some(cell) {
                    self.pointer.reported = Some(cell);
                    let local = pointer::local(rect, cell);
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
            Grab::None => {
                let Some(cell) = outside else { return };
                if self.pointer.reported == Some(cell) || self.modifiers.shift_key() {
                    return;
                }
                if let Hit::Pane(pane, rect) = self.hit_at(cell) {
                    self.pointer.reported = Some(cell);
                    let local = pointer::local(rect, cell);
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
            // A click on a settings row uses it, unless a notice covers it.
            if state == ElementState::Pressed
                && button == MouseButton::Left
                && self.update.is_none()
            {
                let row = self.pointer.cell.map(|(_, row)| usize::from(row));
                if let (Some(row), Some(screen)) = (row, self.settings.as_mut()) {
                    let action = screen.click(row);
                    self.run_settings_action(action);
                    self.request_redraw();
                }
            }
            return;
        }
        let Some(mapped) = mapped(button) else {
            return;
        };
        match state {
            ElementState::Pressed => self.on_press(event_loop, mapped),
            ElementState::Released => self.on_release(mapped),
        }
    }

    fn on_press(&mut self, event_loop: &ActiveEventLoop, button: Button) {
        let Some(cell) = self.pointer.cell else {
            return;
        };
        match self.hit_at(cell) {
            Hit::Tab(crate::chrome::SETTINGS_BUTTON) => {
                if button == Button::Left {
                    self.toggle_settings();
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
                if button == Button::Left && self.tabs.select(index) {
                    self.relayout();
                }
            }
            Hit::Divider(rect, axis) => {
                if button == Button::Left {
                    self.pointer.grab = Grab::Divider { rect, axis };
                }
            }
            Hit::Pane(pane, rect) => self.press_in_pane(pane, rect, cell, button),
            Hit::Nothing => {}
        }
    }

    fn press_in_pane(&mut self, pane: PaneId, rect: Rect, cell: (u16, u16), button: Button) {
        if self.tabs.focused() != Some(pane) && self.tabs.focus_pane(pane) {
            self.request_redraw();
        }
        let local = pointer::local(rect, cell);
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
                let cell = self
                    .cell_metrics()
                    .map(|(size, cells)| {
                        let (x, y) = self.pointer.position;
                        pointer::clamped_cell(x, y, size, cells)
                    })
                    .unwrap_or_default();
                let local = pointer::local(rect, cell);
                self.report(pane, MouseKind::Release(button), local);
            }
            Grab::Selecting { pane, .. } if button == Button::Left => {
                if let Some(terminal) = self.sessions.get(&pane) {
                    terminal.finish_selection();
                }
                self.request_redraw();
            }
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
            let local = pointer::local(rect, cell);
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
        for grab in [divider, selecting, reporting] {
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
