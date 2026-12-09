//! The settings window: its own OS window next to the terminal, drawn on a
//! [`Canvas`].
//!
//! [`build`] turns the settings state into rectangles, labels and clickable
//! zones. It is a pure function of its inputs (text width comes in as a
//! closure), so the layout is tested without a window or a GPU.

use std::sync::Arc;

use crate::canvas::{Canvas, Fill, Label, Rgb, LINE};
use crate::icon;
use crate::renderer::mix;
use myterm_core::settings::{Control, Page, RowView, SettingsAction, SettingsKey, SettingsScreen};
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

const BACKGROUND: Rgb = (0x1e, 0x1e, 0x2e);
const SIDEBAR: Rgb = (0x18, 0x18, 0x25);
const CARD: Rgb = (0x31, 0x32, 0x44);
const FIELD: Rgb = (0x24, 0x24, 0x36);
const TEXT: Rgb = (0xcd, 0xd6, 0xf4);
const MUTED: Rgb = (0xa6, 0xad, 0xc8);
const ACCENT: Rgb = (0x89, 0xb4, 0xfa);
const ON_ACCENT: Rgb = (0x11, 0x11, 0x1b);
const OFF: Rgb = (0x58, 0x5b, 0x70);

const SIDEBAR_WIDTH: f32 = 200.0;
const ITEM_HEIGHT: f32 = 40.0;
const ROW_HEIGHT: f32 = 52.0;
const ROW_GAP: f32 = 8.0;
const MARGIN: f32 = 32.0;
const INNER: f32 = 16.0;

/// What a click can land on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Page(Page),
    /// The body of a row: toggle, cycle forward, edit or press.
    Row(usize),
    Prev(usize),
    Next(usize),
}

/// A clickable rectangle, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub hit: Hit,
}

impl Zone {
    fn contains(&self, (x, y): (f32, f32)) -> bool {
        x >= self.left && x < self.left + self.width && y >= self.top && y < self.top + self.height
    }
}

/// Everything to paint and everything to click, for one frame.
#[derive(Debug, Default)]
pub struct Frame {
    pub fills: Vec<Fill>,
    pub labels: Vec<Label>,
    /// Later zones sit on top of earlier ones.
    pub zones: Vec<Zone>,
}

impl Frame {
    fn fill(&mut self, left: f32, top: f32, width: f32, height: f32, color: Rgb) {
        self.fills.push(Fill {
            left,
            top,
            width,
            height,
            color,
        });
    }

    fn label(&mut self, text: &str, left: f32, top: f32, size: f32, color: Rgb, bold: bool) {
        self.labels.push(Label {
            text: text.to_string(),
            left,
            top,
            size,
            color,
            bold,
        });
    }

    fn zone(&mut self, left: f32, top: f32, width: f32, height: f32, hit: Hit) {
        self.zones.push(Zone {
            left,
            top,
            width,
            height,
            hit,
        });
    }

    /// The topmost zone under `point`.
    pub fn hit_at(&self, point: (f32, f32)) -> Option<Hit> {
        self.zones
            .iter()
            .rev()
            .find(|zone| zone.contains(point))
            .map(|zone| zone.hit)
    }
}

/// Top of a line of `size` text centered in a box starting at `top` and
/// `height` tall.
fn centered(top: f32, height: f32, size: f32) -> f32 {
    top + (height - size * LINE) / 2.0
}

/// Lay out the window at `size` (logical pixels). `measure(text, size, bold)`
/// returns a text width.
pub fn build(
    screen: &SettingsScreen,
    page: Page,
    hover: Option<Hit>,
    size: (f32, f32),
    measure: &mut dyn FnMut(&str, f32, bool) -> f32,
) -> Frame {
    let (width, height) = size;
    let mut frame = Frame::default();

    // Sidebar.
    frame.fill(0.0, 0.0, SIDEBAR_WIDTH, height, SIDEBAR);
    frame.label("Settings", INNER + 4.0, 22.0, 18.0, TEXT, true);
    for (i, item) in Page::ALL.iter().enumerate() {
        let top = 68.0 + i as f32 * (ITEM_HEIGHT + 4.0);
        let (left, item_width) = (10.0, SIDEBAR_WIDTH - 20.0);
        let current = *item == page;
        let hovered = hover == Some(Hit::Page(*item));
        if current {
            frame.fill(
                left,
                top,
                item_width,
                ITEM_HEIGHT,
                mix(SIDEBAR, ACCENT, 0.25),
            );
            frame.fill(left, top, 3.0, ITEM_HEIGHT, ACCENT);
        } else if hovered {
            frame.fill(left, top, item_width, ITEM_HEIGHT, mix(SIDEBAR, CARD, 0.6));
        }
        frame.label(
            item.label(),
            left + INNER,
            centered(top, ITEM_HEIGHT, 15.0),
            15.0,
            if current { TEXT } else { MUTED },
            current,
        );
        frame.zone(left, top, item_width, ITEM_HEIGHT, Hit::Page(*item));
    }

    // Content.
    let left = SIDEBAR_WIDTH + MARGIN;
    let card_width = (width - left - MARGIN).max(120.0);
    frame.label(page.label(), left, 24.0, 24.0, TEXT, true);

    if page == Page::About {
        let (version, path) = screen.about();
        frame.label(&version, left, 88.0, 18.0, TEXT, true);
        frame.label(
            "A fast, native, cross-platform terminal.",
            left,
            118.0,
            14.0,
            MUTED,
            false,
        );
        frame.label("Settings file", left, 164.0, 12.0, MUTED, false);
        frame.label(&path, left, 184.0, 14.0, TEXT, false);
    }

    for (i, row) in screen.rows_on(page).iter().enumerate() {
        let top = 80.0 + i as f32 * (ROW_HEIGHT + ROW_GAP);
        row_card(&mut frame, row, hover, (left, top, card_width), measure);
    }

    let notice = screen.notice();
    if !notice.is_empty() {
        frame.label(notice, left, height - 36.0, 13.0, MUTED, false);
    }
    frame
}

fn row_card(
    frame: &mut Frame,
    row: &RowView,
    hover: Option<Hit>,
    (left, top, width): (f32, f32, f32),
    measure: &mut dyn FnMut(&str, f32, bool) -> f32,
) {
    let hovered =
        matches!(hover, Some(Hit::Row(i) | Hit::Prev(i) | Hit::Next(i)) if i == row.index);
    let card = if hovered {
        mix(CARD, ACCENT, 0.08)
    } else {
        CARD
    };
    frame.fill(left, top, width, ROW_HEIGHT, card);
    if row.selected {
        frame.fill(left, top, 3.0, ROW_HEIGHT, ACCENT);
    }
    frame.label(
        row.label,
        left + INNER,
        centered(top, ROW_HEIGHT, 15.0),
        15.0,
        TEXT,
        false,
    );
    frame.zone(left, top, width, ROW_HEIGHT, Hit::Row(row.index));

    let right = left + width - INNER;
    let middle = |h: f32| top + (ROW_HEIGHT - h) / 2.0;
    match &row.control {
        Control::Toggle(on) => {
            let (w, h) = (46.0, 24.0);
            let x = right - w;
            frame.fill(x, middle(h), w, h, if *on { ACCENT } else { OFF });
            let knob = 18.0;
            let kx = if *on { x + w - knob - 3.0 } else { x + 3.0 };
            frame.fill(
                kx,
                middle(knob),
                knob,
                knob,
                if *on { ON_ACCENT } else { TEXT },
            );
        }
        Control::Choice { label, count } => {
            stepper(frame, row.index, label, *count >= 2, right, top, measure);
        }
        Control::Size(size) => {
            stepper(
                frame,
                row.index,
                &format!("{size} pt"),
                true,
                right,
                top,
                measure,
            );
        }
        Control::Text { text, editing } => {
            let w = 240.0_f32.min(width - 2.0 * INNER - 120.0).max(80.0);
            let x = right - w;
            frame.fill(x, middle(32.0), w, 32.0, FIELD);
            if *editing {
                frame.fill(x, middle(32.0) + 30.0, w, 2.0, ACCENT);
            }
            let shown = if *editing {
                format!("{text}|")
            } else {
                text.clone()
            };
            frame.label(
                &shown,
                x + 10.0,
                centered(middle(32.0), 32.0, 14.0),
                14.0,
                TEXT,
                false,
            );
        }
        Control::Button => {
            let text = "Check now";
            let w = measure(text, 14.0, true) + 32.0;
            let x = right - w;
            frame.fill(x, middle(32.0), w, 32.0, ACCENT);
            frame.label(
                text,
                x + 16.0,
                centered(middle(32.0), 32.0, 14.0),
                14.0,
                ON_ACCENT,
                true,
            );
        }
    }
}

/// `‹ value ›` with a click zone on each arrow. A choice with nothing to pick
/// shows just the value.
fn stepper(
    frame: &mut Frame,
    index: usize,
    value: &str,
    active: bool,
    right: f32,
    top: f32,
    measure: &mut dyn FnMut(&str, f32, bool) -> f32,
) {
    let arrow = 28.0;
    let value_width = measure(value, 14.0, false);
    let value_left = right - arrow - value_width - 8.0;
    let line = centered(top, ROW_HEIGHT, 15.0);
    if !active {
        frame.label(
            value,
            right - value_width,
            centered(top, ROW_HEIGHT, 14.0),
            14.0,
            MUTED,
            false,
        );
        return;
    }
    frame.label(
        "\u{2039}",
        value_left - arrow + 8.0,
        line,
        15.0,
        ACCENT,
        true,
    );
    frame.label(
        value,
        value_left,
        centered(top, ROW_HEIGHT, 14.0),
        14.0,
        TEXT,
        false,
    );
    frame.label("\u{203a}", right - arrow + 8.0, line, 15.0, ACCENT, true);
    frame.zone(
        value_left - arrow - 4.0,
        top,
        arrow + 4.0,
        ROW_HEIGHT,
        Hit::Prev(index),
    );
    frame.zone(
        right - arrow,
        top,
        arrow + INNER,
        ROW_HEIGHT,
        Hit::Next(index),
    );
}

/// What the window asks of the application after an event.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    None,
    Close,
    Act(SettingsAction),
}

pub struct SettingsWindow {
    window: Arc<Window>,
    canvas: Canvas,
    screen: SettingsScreen,
    page: Page,
    hover: Option<Hit>,
    pointer: (f32, f32),
    frame: Frame,
}

impl SettingsWindow {
    pub fn open(
        event_loop: &ActiveEventLoop,
        display: OwnedDisplayHandle,
        screen: SettingsScreen,
    ) -> Result<Self, String> {
        let attributes = icon::apply(Window::default_attributes())
            .with_title("myTerm Settings")
            .with_inner_size(LogicalSize::new(760.0, 520.0))
            .with_min_inner_size(LogicalSize::new(560.0, 380.0));
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|err| format!("failed to create the settings window: {err}"))?,
        );
        let canvas = Canvas::new(Arc::clone(&window), display)?;
        let mut this = Self {
            window,
            canvas,
            screen,
            page: Page::Terminal,
            hover: None,
            pointer: (-1.0, -1.0),
            frame: Frame::default(),
        };
        this.select_first_row();
        this.window.request_redraw();
        Ok(this)
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn focus(&self) {
        self.window.set_minimized(false);
        self.window.focus_window();
    }

    pub fn set_notice(&mut self, text: &str) {
        self.screen.set_notice(text);
        self.window.request_redraw();
    }

    fn select_first_row(&mut self) {
        if let Some(row) = self.screen.rows_on(self.page).first() {
            self.screen.select(row.index);
        }
    }

    fn go_to(&mut self, page: Page) {
        if self.screen.is_editing() {
            return;
        }
        self.page = page;
        self.select_first_row();
    }

    fn shift_page(&mut self, by: isize) {
        let at = Page::ALL.iter().position(|p| *p == self.page).unwrap_or(0) as isize;
        let next = (at + by).rem_euclid(Page::ALL.len() as isize) as usize;
        self.go_to(Page::ALL[next]);
    }

    /// Move the selection `by` rows within the page.
    fn shift_row(&mut self, by: isize) {
        let rows = self.screen.rows_on(self.page);
        if rows.is_empty() {
            return;
        }
        let at = rows.iter().position(|r| r.selected).unwrap_or(0) as isize;
        let next = (at + by).rem_euclid(rows.len() as isize) as usize;
        self.screen.select(rows[next].index);
    }

    fn selected_row(&self) -> Option<usize> {
        self.screen
            .rows_on(self.page)
            .iter()
            .find(|r| r.selected)
            .map(|r| r.index)
    }

    fn click(&mut self) -> Outcome {
        match self.frame.hit_at(self.pointer) {
            Some(Hit::Page(page)) => {
                self.go_to(page);
                Outcome::None
            }
            Some(Hit::Row(i)) => Outcome::Act(self.screen.activate_row(i)),
            Some(Hit::Prev(i)) => Outcome::Act(self.screen.adjust_row(i, -1)),
            Some(Hit::Next(i)) => Outcome::Act(self.screen.adjust_row(i, 1)),
            None => Outcome::None,
        }
    }

    fn key(&mut self, event: &KeyEvent) -> Outcome {
        if event.state != ElementState::Pressed {
            return Outcome::None;
        }
        if self.screen.is_editing() {
            let key = match &event.logical_key {
                Key::Named(NamedKey::Enter) => Some(SettingsKey::Enter),
                Key::Named(NamedKey::Escape) => Some(SettingsKey::Escape),
                Key::Named(NamedKey::Backspace) => Some(SettingsKey::Backspace),
                _ => event
                    .text
                    .as_ref()
                    .and_then(|text| text.chars().next())
                    .map(SettingsKey::Char),
            };
            return match key {
                Some(key) => Outcome::Act(self.screen.press(key)),
                None => Outcome::None,
            };
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => return Outcome::Close,
            Key::Named(NamedKey::ArrowUp) => self.shift_row(-1),
            Key::Named(NamedKey::ArrowDown) => self.shift_row(1),
            Key::Named(NamedKey::PageUp) => self.shift_page(-1),
            Key::Named(NamedKey::PageDown) | Key::Named(NamedKey::Tab) => self.shift_page(1),
            Key::Named(NamedKey::ArrowLeft) => {
                if let Some(i) = self.selected_row() {
                    return Outcome::Act(self.screen.adjust_row(i, -1));
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                if let Some(i) = self.selected_row() {
                    return Outcome::Act(self.screen.adjust_row(i, 1));
                }
            }
            Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => {
                if let Some(i) = self.selected_row() {
                    return Outcome::Act(self.screen.activate_row(i));
                }
            }
            _ => {}
        }
        Outcome::None
    }

    pub fn on_event(&mut self, event: &WindowEvent) -> Outcome {
        let outcome = match event {
            WindowEvent::CloseRequested => Outcome::Close,
            WindowEvent::Resized(size) => {
                self.canvas.resize(*size);
                Outcome::None
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.canvas.set_scale(*scale_factor);
                Outcome::None
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self.window.scale_factor() as f32;
                self.pointer = (position.x as f32 / scale, position.y as f32 / scale);
                self.hover = self.frame.hit_at(self.pointer);
                Outcome::None
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer = (-1.0, -1.0);
                self.hover = None;
                Outcome::None
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => self.click(),
            WindowEvent::KeyboardInput { event, .. } => self.key(event),
            WindowEvent::RedrawRequested => {
                self.redraw();
                return Outcome::None;
            }
            _ => return Outcome::None,
        };
        self.window.request_redraw();
        outcome
    }

    fn redraw(&mut self) {
        let size = self.canvas.logical_size();
        let canvas = &mut self.canvas;
        let frame = build(
            &self.screen,
            self.page,
            self.hover,
            size,
            &mut |text, px, bold| canvas.text_width(text, px, bold),
        );
        if self.canvas.render(BACKGROUND, &frame.fills, &frame.labels) {
            self.window.request_redraw();
        }
        self.frame = frame;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myterm_core::settings::Themes;
    use myterm_core::Config;

    fn screen() -> SettingsScreen {
        let shells = ["/bin/zsh".to_string(), "/bin/bash".to_string()];
        let config = Config {
            shell: Some("/bin/zsh".into()),
            ..Config::default()
        };
        SettingsScreen::new(
            &config,
            &shells,
            &Themes::default(),
            "1.0.0",
            "/c/config.toml",
        )
    }

    fn frame(page: Page, size: (f32, f32)) -> Frame {
        build(&screen(), page, None, size, &mut |text, px, _| {
            text.chars().count() as f32 * px * 0.5
        })
    }

    #[test]
    fn the_sidebar_lists_every_page_and_a_click_on_one_picks_it() {
        let f = frame(Page::Terminal, (760.0, 520.0));
        for page in Page::ALL {
            assert!(f
                .labels
                .iter()
                .any(|l| l.text == page.label() && l.left < SIDEBAR_WIDTH));
        }
        let about = f
            .zones
            .iter()
            .find(|z| z.hit == Hit::Page(Page::About))
            .expect("a zone for About");
        let middle = (
            about.left + about.width / 2.0,
            about.top + about.height / 2.0,
        );
        assert_eq!(f.hit_at(middle), Some(Hit::Page(Page::About)));
    }

    #[test]
    fn every_row_of_the_page_gets_a_card_label_and_a_zone() {
        let f = frame(Page::Terminal, (760.0, 520.0));
        for label in ["Shell", "Font", "Font size", "Bold text"] {
            assert!(f.labels.iter().any(|l| l.text == label), "{label}");
        }
        let rows = f
            .zones
            .iter()
            .filter(|z| matches!(z.hit, Hit::Row(_)))
            .count();
        assert_eq!(rows, 4);
    }

    #[test]
    fn arrows_beat_the_row_body_and_the_right_arrow_is_the_next_one() {
        let f = frame(Page::Terminal, (760.0, 520.0));
        let size_row = screen().rows_on(Page::Terminal)[2].index;
        let next = f
            .zones
            .iter()
            .find(|z| z.hit == Hit::Next(size_row))
            .expect("next arrow");
        assert_eq!(
            f.hit_at((next.left + 4.0, next.top + 10.0)),
            Some(Hit::Next(size_row))
        );
        let row = f
            .zones
            .iter()
            .find(|z| z.hit == Hit::Row(size_row))
            .expect("row body");
        assert_eq!(
            f.hit_at((row.left + 20.0, row.top + 10.0)),
            Some(Hit::Row(size_row))
        );
    }

    #[test]
    fn the_about_page_shows_the_version_and_the_settings_file() {
        let f = frame(Page::About, (760.0, 520.0));
        assert!(f.labels.iter().any(|l| l.text == "myTerm 1.0.0"));
        assert!(f.labels.iter().any(|l| l.text == "/c/config.toml"));
    }

    #[test]
    fn a_narrow_window_keeps_every_card_inside_the_content_area() {
        let f = frame(Page::Terminal, (560.0, 380.0));
        for fill in f.fills.iter().filter(|fill| fill.height == ROW_HEIGHT) {
            assert!(fill.left + fill.width <= 560.0 - MARGIN + 0.01);
        }
    }
}
