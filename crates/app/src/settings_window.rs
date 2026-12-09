//! The settings window: its own OS window next to the terminal, drawn on a
//! [`Canvas`].
//!
//! [`build`] turns the settings state into rectangles, labels and clickable
//! zones. It is a pure function of its inputs (text width comes in as a
//! closure), so the layout is tested without a window or a GPU.

use std::sync::Arc;

use crate::canvas::{Canvas, Clip, Fill, Label, Rgb, LINE};
use crate::icon;
use crate::renderer::{contrast_text, mix};
use crate::shortcuts;
use myterm_core::palette::parse_hex;
use myterm_core::settings::{Control, Page, RowView, SettingsAction, SettingsKey, SettingsScreen};
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, OwnedDisplayHandle};
use winit::keyboard::{Key, ModifiersState, NamedKey};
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
const PREVIEW_HEIGHT: f32 = 112.0;
/// Top of the first row, under the page title.
const CONTENT_TOP: f32 = 80.0;

/// Text width: `(text, size, bold, monospace)` in, logical pixels out.
type Measure<'a> = &'a mut dyn FnMut(&str, f32, bool, bool) -> f32;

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
    /// Inside the scrolling area: only clickable where it is not clipped.
    pub scrolls: bool,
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
    /// Where the scrolling items are clipped.
    pub clip: Option<Clip>,
    /// The scroll offset used, after limiting it to the content.
    pub scroll: f32,
    /// New items are part of the scrolling area.
    scrolling: bool,
}

impl Frame {
    fn fill(&mut self, left: f32, top: f32, width: f32, height: f32, color: Rgb) {
        self.fills.push(Fill {
            left,
            top,
            width,
            height,
            color,
            scrolls: self.scrolling,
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
            mono: false,
            scrolls: self.scrolling,
        });
    }

    fn mono_label(&mut self, text: &str, left: f32, top: f32, size: f32, color: Rgb) {
        self.label(text, left, top, size, color, false);
        if let Some(label) = self.labels.last_mut() {
            label.mono = true;
        }
    }

    fn zone(&mut self, left: f32, top: f32, width: f32, height: f32, hit: Hit) {
        self.zones.push(Zone {
            left,
            top,
            width,
            height,
            hit,
            scrolls: self.scrolling,
        });
    }

    /// The topmost zone under `point`.
    pub fn hit_at(&self, point: (f32, f32)) -> Option<Hit> {
        let visible = |zone: &Zone| {
            !zone.scrolls
                || self
                    .clip
                    .is_none_or(|clip| point.1 >= clip.top && point.1 < clip.bottom)
        };
        self.zones
            .iter()
            .rev()
            .find(|zone| zone.contains(point) && visible(zone))
            .map(|zone| zone.hit)
    }
}

/// Top of a line of `size` text centered in a box starting at `top` and
/// `height` tall.
fn centered(top: f32, height: f32, size: f32) -> f32 {
    top + (height - size * LINE) / 2.0
}

/// Lay out the window at `size` (logical pixels). `measure(text, size, bold, monospace)`
/// returns a text width.
pub fn build(
    screen: &SettingsScreen,
    page: Page,
    hover: Option<Hit>,
    size: (f32, f32),
    scroll: f32,
    follow: Option<usize>,
    measure: Measure<'_>,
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

    // The rows scroll under the page title, clipped above the notice.
    let clip = Clip {
        top: CONTENT_TOP - 8.0,
        bottom: height - 44.0,
    };
    let rows = screen.rows_on(page);
    let mut first = CONTENT_TOP;
    if page == Page::Colors {
        first += PREVIEW_HEIGHT + 16.0;
    }
    let row_top = |i: usize| first + i as f32 * (ROW_HEIGHT + ROW_GAP);
    let end = rows
        .len()
        .checked_sub(1)
        .map_or(first, |last| row_top(last) + ROW_HEIGHT);
    let max_scroll = (end + 8.0 - clip.bottom).max(0.0);
    let mut scroll = scroll.clamp(0.0, max_scroll);
    // Bring the followed row fully into view.
    if let Some(at) = follow.and_then(|index| rows.iter().position(|r| r.index == index)) {
        let (top, bottom) = (row_top(at), row_top(at) + ROW_HEIGHT);
        if top - scroll < clip.top + 8.0 {
            scroll = top - clip.top - 8.0;
        } else if bottom - scroll > clip.bottom - 8.0 {
            scroll = bottom - clip.bottom + 8.0;
        }
        scroll = scroll.clamp(0.0, max_scroll);
    }
    frame.clip = Some(clip);
    frame.scroll = scroll;
    frame.scrolling = true;
    if page == Page::Colors {
        preview(
            &mut frame,
            screen,
            (left, CONTENT_TOP - scroll, card_width),
            measure,
        );
    }
    for (i, row) in rows.iter().enumerate() {
        let top = row_top(i) - scroll;
        row_card(&mut frame, row, hover, (left, top, card_width), measure);
    }
    frame.scrolling = false;
    if max_scroll > 0.0 {
        // A thin thumb at the right edge: where the view sits in the content.
        let track = clip.bottom - clip.top;
        let thumb = (track * track / (track + max_scroll)).max(24.0);
        let at = clip.top + (track - thumb) * scroll / max_scroll;
        frame.fill(width - 8.0, at, 4.0, thumb, OFF);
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
    measure: Measure<'_>,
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
        Control::Count { value, unit } => {
            stepper(
                frame,
                row.index,
                &format!("{value} {unit}"),
                true,
                right,
                top,
                measure,
            );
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
        Control::Color { value, editing } => {
            let swatch = 28.0;
            let color = parse_hex(value);
            let w = 112.0;
            let x = right - swatch - 10.0 - w;
            frame.fill(x, middle(32.0), w, 32.0, FIELD);
            if *editing {
                frame.fill(x, middle(32.0) + 30.0, w, 2.0, ACCENT);
            }
            let shown = match (*editing, value.is_empty()) {
                (true, _) => format!("{value}|"),
                (false, true) => "auto".to_string(),
                (false, false) => value.clone(),
            };
            let tint = if value.is_empty() && !editing {
                MUTED
            } else {
                TEXT
            };
            frame.mono_label(
                &shown,
                x + 10.0,
                centered(middle(32.0), 32.0, 14.0),
                14.0,
                tint,
            );
            if let Some(color) = color {
                frame.fill(
                    right - swatch - 1.0,
                    middle(swatch) - 1.0,
                    swatch + 2.0,
                    swatch + 2.0,
                    OFF,
                );
                frame.fill(right - swatch, middle(swatch), swatch, swatch, color);
            }
        }
        Control::Shortcut {
            keys,
            custom,
            capturing,
        } => {
            let w = 190.0_f32.min(width * 0.4);
            let x = right - w;
            frame.fill(x, middle(32.0), w, 32.0, FIELD);
            if *capturing {
                frame.fill(x, middle(32.0) + 30.0, w, 2.0, ACCENT);
            }
            let (shown, tint) = match (*capturing, keys.as_str(), *custom) {
                (true, ..) => ("Press the keys...", ACCENT),
                (false, "unbound", _) => ("unbound", MUTED),
                (false, _, true) => (keys.as_str(), ACCENT),
                (false, _, false) => (keys.as_str(), TEXT),
            };
            frame.label(
                shown,
                x + 10.0,
                centered(middle(32.0), 32.0, 13.0),
                13.0,
                tint,
                false,
            );
        }
        Control::Button(text) => {
            let w = measure(text, 14.0, true, false) + 32.0;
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

/// A sample of terminal output in the colors being edited, so a change is seen
/// before it is judged.
fn preview(
    frame: &mut Frame,
    screen: &SettingsScreen,
    (left, top, width): (f32, f32, f32),
    measure: Measure<'_>,
) {
    let rows = screen.rows_on(Page::Colors);
    let color_of = |label: &str, fallback: Rgb| {
        rows.iter()
            .find(|r| r.label == label)
            .and_then(|r| match &r.control {
                Control::Color { value, .. } => parse_hex(value),
                _ => None,
            })
            .unwrap_or(fallback)
    };
    let text = color_of("Text", TEXT);
    let background = color_of("Background", BACKGROUND);
    let cursor = color_of("Cursor", TEXT);
    let selection = color_of("Selection fill", ACCENT);
    // An empty selection text is automatic contrast: not a color, so the
    // fallback applies.
    let selection_text = color_of("Selection text", contrast_text(selection));

    frame.fill(
        left - 1.0,
        top - 1.0,
        width + 2.0,
        PREVIEW_HEIGHT + 2.0,
        OFF,
    );
    frame.fill(left, top, width, PREVIEW_HEIGHT, background);
    let size = 14.0;
    let cell = measure("M", size, false, true);
    let line = size * LINE + 2.0;
    let x = left + INNER;
    let y = |n: f32| top + 14.0 + n * line;

    let (blue, green, red) = ((0x72, 0x9f, 0xcf), (0x8a, 0xe2, 0x34), (0xef, 0x29, 0x29));
    frame.mono_label("~/myterm", x, y(0.0), size, blue);
    frame.mono_label("$ cargo test", x + cell * 9.0, y(0.0), size, text);
    frame.mono_label("test result:", x, y(1.0), size, text);
    frame.mono_label("ok", x + cell * 13.0, y(1.0), size, green);
    frame.mono_label("3 passed;", x + cell * 16.0, y(1.0), size, text);
    frame.mono_label("1 failed", x + cell * 26.0, y(1.0), size, red);
    frame.mono_label("select", x, y(2.0), size, text);
    let picked = "some text";
    frame.fill(
        x + cell * 7.0,
        y(2.0),
        cell * picked.len() as f32,
        size * LINE,
        selection,
    );
    frame.mono_label(picked, x + cell * 7.0, y(2.0), size, selection_text);
    frame.mono_label("to copy", x + cell * 17.0, y(2.0), size, text);
    frame.mono_label("$", x, y(3.0), size, text);
    frame.fill(x + cell * 2.0, y(3.0), cell, size * LINE, cursor);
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
    measure: Measure<'_>,
) {
    let arrow = 28.0;
    let value_width = measure(value, 14.0, false, false);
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
    scroll: f32,
    modifiers: ModifiersState,
    /// A row to bring into view on the next frame, after a key moved to it.
    follow: Option<usize>,
}

impl SettingsWindow {
    pub fn open(
        event_loop: &ActiveEventLoop,
        display: OwnedDisplayHandle,
        screen: SettingsScreen,
    ) -> Result<Self, String> {
        let attributes = icon::apply(Window::default_attributes())
            .with_title("myTerm Settings")
            .with_inner_size(LogicalSize::new(900.0, 680.0))
            .with_min_inner_size(LogicalSize::new(760.0, 620.0));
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
            scroll: 0.0,
            modifiers: ModifiersState::empty(),
            follow: None,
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
        self.scroll = 0.0;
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
        self.follow = Some(rows[next].index);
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
        if self.screen.is_capturing() {
            if event.repeat {
                return Outcome::None;
            }
            return match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    Outcome::Act(self.screen.press(SettingsKey::Escape))
                }
                Key::Named(NamedKey::Backspace) if self.modifiers.is_empty() => {
                    Outcome::Act(self.screen.press(SettingsKey::Backspace))
                }
                key => match shortcuts::chord_of(key, self.modifiers) {
                    Some(chord) => Outcome::Act(self.screen.capture(chord)),
                    None => Outcome::None,
                },
            };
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
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y * 48.0,
                    MouseScrollDelta::PixelDelta(p) => {
                        p.y as f32 / self.window.scale_factor() as f32
                    }
                };
                self.scroll -= lines;
                self.hover = self.frame.hit_at(self.pointer);
                Outcome::None
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                return Outcome::None;
            }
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
            self.scroll,
            self.follow.take(),
            &mut |text, px, bold, mono| canvas.text_width(text, px, bold, mono),
        );
        self.scroll = frame.scroll;
        let clip = frame.clip.unwrap_or(Clip {
            top: 0.0,
            bottom: size.1,
        });
        if self
            .canvas
            .render(BACKGROUND, &frame.fills, &frame.labels, clip)
        {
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
        build(
            &screen(),
            page,
            None,
            size,
            0.0,
            None,
            &mut |text, px, _, _| text.chars().count() as f32 * px * 0.5,
        )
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
        for (page, labels) in [
            (Page::Terminal, &["Shell", "Scrollback"][..]),
            (
                Page::Text,
                &["Font", "Font size", "Bold text", "Line height", "Ligatures"][..],
            ),
            (Page::Cursor, &["Shape", "Blink"][..]),
        ] {
            let f = frame(page, (760.0, 520.0));
            for label in labels {
                assert!(f.labels.iter().any(|l| l.text == *label), "{label}");
            }
            let rows = f
                .zones
                .iter()
                .filter(|z| matches!(z.hit, Hit::Row(_)))
                .count();
            assert_eq!(rows, labels.len(), "{page:?}");
        }
    }

    #[test]
    fn arrows_beat_the_row_body_and_the_right_arrow_is_the_next_one() {
        let f = frame(Page::Text, (760.0, 520.0));
        let size_row = screen().rows_on(Page::Text)[1].index;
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
    fn the_colors_page_previews_the_colors_and_shows_a_swatch_for_each() {
        let f = frame(Page::Colors, (880.0, 680.0));
        let has_fill = |color: Rgb| f.fills.iter().any(|fill| fill.color == color);
        // The preview paints the theme background, the selection and the cursor.
        assert!(has_fill((0x1e, 0x1e, 0x2e)));
        assert!(has_fill((0x89, 0xb4, 0xfa)));
        assert!(has_fill((0xf5, 0xe0, 0xdc)));
        for text in ["some text", "ok", "1 failed"] {
            assert!(f.labels.iter().any(|l| l.text == text && l.mono), "{text}");
        }
        // Six rows: the preset and five colors, each clickable.
        let rows = f
            .zones
            .iter()
            .filter(|z| matches!(z.hit, Hit::Row(_)))
            .count();
        assert_eq!(rows, 6);
        assert!(
            f.labels.iter().any(|l| l.text == "auto"),
            "selection text starts automatic"
        );
    }

    #[test]
    fn automatic_selection_text_is_black_on_a_light_fill_in_the_preview() {
        let f = frame(Page::Colors, (880.0, 680.0));
        let picked = f.labels.iter().find(|l| l.text == "some text").unwrap();
        assert_eq!(picked.color, (0, 0, 0));
    }

    #[test]
    fn the_colors_page_fits_the_smallest_window() {
        let f = frame(Page::Colors, (760.0, 620.0));
        for fill in f.fills.iter().filter(|fill| fill.height == ROW_HEIGHT) {
            assert!(
                fill.top + fill.height <= 620.0 - 36.0,
                "a row runs under the notice"
            );
        }
    }

    fn scrolled(page: Page, size: (f32, f32), scroll: f32, follow: Option<usize>) -> Frame {
        build(
            &screen(),
            page,
            None,
            size,
            scroll,
            follow,
            &mut |text, px, _, _| text.chars().count() as f32 * px * 0.5,
        )
    }

    fn first_card_top(f: &Frame) -> f32 {
        f.fills
            .iter()
            .find(|fill| fill.scrolls && fill.height == ROW_HEIGHT)
            .map(|fill| fill.top)
            .unwrap()
    }

    #[test]
    fn a_page_taller_than_the_window_scrolls_and_stops_at_its_ends() {
        let size = (880.0, 420.0);
        let at_top = scrolled(Page::Colors, size, 0.0, None);
        assert_eq!(at_top.scroll, 0.0);
        let moved = scrolled(Page::Colors, size, 60.0, None);
        assert_eq!(moved.scroll, 60.0);
        assert_eq!(first_card_top(&at_top) - first_card_top(&moved), 60.0);
        let past_the_end = scrolled(Page::Colors, size, 10_000.0, None);
        assert!(past_the_end.scroll > 60.0 && past_the_end.scroll < 10_000.0);
        assert_eq!(scrolled(Page::Colors, size, -50.0, None).scroll, 0.0);
        // A page that fits never scrolls.
        assert_eq!(
            scrolled(Page::Updates, (880.0, 680.0), 500.0, None).scroll,
            0.0
        );
    }

    #[test]
    fn scrolled_out_rows_cannot_be_clicked_through_the_header_or_the_notice() {
        let size = (880.0, 420.0);
        let f = scrolled(Page::Colors, size, 0.0, None);
        let clip = f.clip.unwrap();
        let last = f
            .zones
            .iter()
            .rfind(|z| matches!(z.hit, Hit::Row(_)))
            .unwrap();
        assert!(last.top > clip.bottom, "the last row starts below the view");
        let x = last.left + 20.0;
        assert_eq!(f.hit_at((x, last.top + 10.0)), None);
        // Scrolled to the end, the same row is under the pointer.
        let end = scrolled(Page::Colors, size, 10_000.0, None);
        let last = end
            .zones
            .iter()
            .rfind(|z| matches!(z.hit, Hit::Row(_)))
            .unwrap();
        assert_eq!(
            end.hit_at((x, last.top + 10.0)),
            Some(last.hit),
            "the last row is reachable"
        );
    }

    #[test]
    fn following_a_row_scrolls_just_enough_to_show_it() {
        let size = (880.0, 420.0);
        let rows = screen().rows_on(Page::Colors);
        let last = rows.last().unwrap().index;
        let f = scrolled(Page::Colors, size, 0.0, Some(last));
        assert!(f.scroll > 0.0);
        let clip = f.clip.unwrap();
        let zone = f.zones.iter().find(|z| z.hit == Hit::Row(last)).unwrap();
        assert!(zone.top + zone.height <= clip.bottom && zone.top >= clip.top);
        // Already visible: no movement.
        let first = rows[0].index;
        assert_eq!(scrolled(Page::Colors, size, 0.0, Some(first)).scroll, 0.0);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn the_keys_page_lists_a_row_per_command_with_its_shortcut_and_a_reset_button() {
        let f = frame(Page::Keys, (900.0, 680.0));
        for text in ["New tab", "Ctrl+Shift+T", "Reset all", "Shortcuts"] {
            assert!(f.labels.iter().any(|l| l.text == text), "{text}");
        }
        let rows = f
            .zones
            .iter()
            .filter(|z| matches!(z.hit, Hit::Row(_)))
            .count();
        assert_eq!(rows, 1 + myterm_core::keymap::Command::ALL.len());
        // More rows than fit: the page scrolls.
        assert!(scrolled(Page::Keys, (900.0, 680.0), 10_000.0, None).scroll > 0.0);
    }

    #[test]
    fn the_about_page_shows_the_version_and_the_settings_file() {
        let f = frame(Page::About, (760.0, 520.0));
        assert!(f.labels.iter().any(|l| l.text == "myTerm 1.0.0"));
        assert!(f.labels.iter().any(|l| l.text == "/c/config.toml"));
    }

    #[test]
    fn a_narrow_window_keeps_every_card_inside_the_content_area() {
        let f = frame(Page::Terminal, (760.0, 380.0));
        for fill in f.fills.iter().filter(|fill| fill.height == ROW_HEIGHT) {
            assert!(fill.left + fill.width <= 760.0 - MARGIN + 0.01);
        }
    }
}
