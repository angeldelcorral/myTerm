//! The settings: edit the configuration without opening `config.toml`.
//!
//! A plain state machine. The settings window shows [`SettingsScreen::rows_on`]
//! and feeds it clicks and keys; the application saves whatever
//! [`SettingsAction::Save`] reports.

use std::collections::BTreeMap;

use crate::config::{Config, CursorShape};
use crate::keymap::{Chord, Command, KeyBinding, Keymap};
use crate::palette::{normalize_hex, preset_of, ThemeKey, PRESETS};
use crate::themes::Theme;

/// Smallest and largest font size the screen offers, in points.
pub const MIN_FONT_SIZE: f32 = 8.0;
pub const MAX_FONT_SIZE: f32 = 40.0;
/// Most scrollback lines the settings offer.
pub const MAX_SCROLLBACK: u32 = 100_000;

/// A setting the user changed, to be written to the config file.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Shell(String),
    FontFamily(String),
    FontSize(f32),
    FontBold(bool),
    ZshTheme(String),
    BashTheme(String),
    PoshTheme(String),
    UpdateCheck(bool),
    CursorShape(CursorShape),
    CursorBlink(bool),
    /// Line height in percent of the font size (130 means 1.3).
    LineHeight(u32),
    Ligatures(bool),
    /// Window background opacity in percent.
    Opacity(u32),
    /// A shortcut for `command`, or none (`None`) so it has no shortcut.
    Shortcut {
        command: Command,
        chord: Option<String>,
    },
    /// Every shortcut back to its default.
    ResetShortcuts,
    /// Lines of scrollback kept per pane.
    Scrollback(u32),
    WindowWidth(u32),
    WindowHeight(u32),
    WindowTitle(String),
    /// One or more `[theme]` colors, each as `#rrggbb` (empty selection text
    /// means automatic contrast).
    Colors(Vec<(ThemeKey, String)>),
    /// Make myTerm the terminal other programs open (Linux).
    DefaultTerminal(bool),
}

/// What the application must do after a key.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsAction {
    None,
    Close,
    Save(Change),
    CheckUpdates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    Backspace,
    Char(char),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Shell,
    FontFamily,
    FontSize,
    FontStyle,
    ZshTheme,
    BashTheme,
    PoshTheme,
    DefaultTerminal,
    BackgroundCheck,
    CheckNow,
    ColorPreset,
    Color(ThemeKey),
    Scrollback,
    WindowWidth,
    WindowHeight,
    WindowTitle,
    Shortcut(Command),
    ResetShortcuts,
    CursorShape,
    CursorBlink,
    LineHeight,
    Ligatures,
    Opacity,
}

/// What each row looks like and how it reacts.
enum Kind {
    /// Pick one of a list with Left/Right.
    Choice {
        options: Vec<(String, String)>,
        at: usize,
    },
    /// Free text, edited after Enter.
    Text(String),
    Size(f32),
    /// A whole number moved in steps within a range.
    Count {
        value: u32,
        step: u32,
        min: u32,
        max: u32,
        unit: &'static str,
    },
    Toggle(bool),
    /// A button with its caption.
    Button(&'static str),
    /// A keyboard shortcut, captured by pressing it.
    Shortcut,
    /// A `#rrggbb` color; empty means automatic.
    Color(String),
}

struct Row {
    field: Field,
    label: &'static str,
    kind: Kind,
}

/// A page of the settings window's sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Terminal,
    Text,
    Colors,
    Cursor,
    Window,
    Keys,
    ShellThemes,
    Updates,
    About,
}

impl Page {
    /// Every page, in sidebar order.
    pub const ALL: [Page; 9] = [
        Page::Terminal,
        Page::Text,
        Page::Colors,
        Page::Cursor,
        Page::Window,
        Page::Keys,
        Page::ShellThemes,
        Page::Updates,
        Page::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Terminal => "Terminal",
            Page::Text => "Text",
            Page::Colors => "Colors",
            Page::Cursor => "Cursor",
            Page::Window => "Window",
            Page::Keys => "Keys",
            Page::ShellThemes => "Shell themes",
            Page::Updates => "Updates",
            Page::About => "About",
        }
    }
}

/// How a setting is drawn and used in the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Toggle(bool),
    /// One of several values; `count` below 2 means there is nothing to pick.
    ///
    /// `list` is set when the values are too many to cycle through: the window
    /// shows them as a list to pick from (see [`SettingsScreen::choices`]).
    Choice {
        label: String,
        count: usize,
        list: bool,
    },
    /// Free text; `editing` while the user is typing into it.
    Text {
        text: String,
        editing: bool,
    },
    Size(f32),
    /// A whole number with its unit, moved with the arrows.
    Count {
        value: u32,
        unit: &'static str,
    },
    /// A button with its caption.
    Button(&'static str),
    /// A shortcut: the keys as shown (`unbound` when none), whether it differs
    /// from the default, and whether it is waiting for a new one.
    Shortcut {
        keys: String,
        custom: bool,
        capturing: bool,
    },
    /// A color: `value` is the `#rrggbb` shown (or the text being typed), empty
    /// meaning automatic.
    Color {
        value: String,
        editing: bool,
    },
}

/// One setting as the window shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct RowView {
    /// Position among all rows, the handle for `select`, `activate_row` and
    /// `adjust_row`.
    pub index: usize,
    pub label: &'static str,
    pub control: Control,
    pub selected: bool,
}

impl Field {
    fn page(self) -> Page {
        match self {
            Field::Shell | Field::DefaultTerminal | Field::Scrollback => Page::Terminal,
            Field::FontFamily
            | Field::FontSize
            | Field::FontStyle
            | Field::LineHeight
            | Field::Ligatures => Page::Text,
            Field::CursorShape | Field::CursorBlink => Page::Cursor,
            Field::WindowWidth | Field::WindowHeight | Field::WindowTitle | Field::Opacity => {
                Page::Window
            }
            Field::Shortcut(_) | Field::ResetShortcuts => Page::Keys,
            Field::ZshTheme | Field::BashTheme | Field::PoshTheme => Page::ShellThemes,
            Field::BackgroundCheck | Field::CheckNow => Page::Updates,
            Field::ColorPreset | Field::Color(_) => Page::Colors,
        }
    }

    /// Where the row sits among the rows of its page.
    fn order(self) -> usize {
        match self {
            Field::Shell => 0,
            Field::FontFamily => 1,
            Field::FontSize => 2,
            Field::FontStyle => 3,
            Field::DefaultTerminal => 4,
            Field::Scrollback => 5,
            Field::LineHeight => 6,
            Field::Ligatures => 7,
            Field::CursorShape => 8,
            Field::CursorBlink => 9,
            Field::WindowTitle => 40,
            Field::WindowWidth => 41,
            Field::WindowHeight => 42,
            Field::Opacity => 43,
            Field::ResetShortcuts => 49,
            Field::Shortcut(command) => {
                50 + Command::ALL.iter().position(|c| *c == command).unwrap_or(0)
            }
            Field::ColorPreset => 5,
            Field::Color(key) => 6 + ThemeKey::ALL.iter().position(|k| *k == key).unwrap_or(0),
            Field::ZshTheme => 20,
            Field::BashTheme => 21,
            Field::PoshTheme => 22,
            Field::BackgroundCheck => 30,
            Field::CheckNow => 31,
        }
    }
}

/// The themes found on this machine, for the three theme rows.
#[derive(Debug, Clone, Default)]
pub struct Themes {
    pub zsh: Vec<Theme>,
    pub bash: Vec<Theme>,
    pub posh: Vec<Theme>,
}

pub struct SettingsScreen {
    rows: Vec<Row>,
    selected: usize,
    /// The text being typed into a text row, when editing.
    editing: Option<String>,
    notice: String,
    /// The shortcut row waiting for a key press.
    capturing: Option<usize>,
    /// `[keys]` as written, and the shortcuts they give.
    overrides: BTreeMap<String, KeyBinding>,
    keymap: Keymap,
    version: String,
    config_path: String,
}

/// Choices with more values than this are picked from a list, not cycled.
const LIST_FROM: usize = 5;

/// The value that asks for the system's own monospace font.
const SYSTEM_MONOSPACE: &str = "monospace";

/// The change that picking `value` on the row `field` makes.
fn choice_change(field: Field, value: String) -> Change {
    match field {
        Field::Shell => Change::Shell(value),
        Field::FontFamily => Change::FontFamily(value),
        Field::ZshTheme => Change::ZshTheme(value),
        Field::BashTheme => Change::BashTheme(value),
        Field::CursorShape => Change::CursorShape(
            CursorShape::ALL
                .into_iter()
                .find(|s| s.name() == value)
                .unwrap_or_default(),
        ),
        _ => Change::PoshTheme(value),
    }
}

/// The option to show for `current`, adding it when it is not in the list so a
/// value the user wrote by hand is never lost.
fn choice(mut options: Vec<(String, String)>, current: &str) -> Kind {
    let at = match options.iter().position(|(_, value)| value == current) {
        Some(at) => at,
        None => {
            options.push((current.to_string(), current.to_string()));
            options.len() - 1
        }
    };
    Kind::Choice { options, at }
}

/// How a shell reads in the Shell row: its name, plus a hint for the ones that
/// are easy to confuse (`pwsh` and `powershell`).
fn shell_option_label(shell: &str) -> String {
    crate::picker::shell_label(shell_name(shell))
}

/// The entry of `shells` that is the same program as `current`, else `current`.
fn known_shell_value(shells: &[String], current: &str) -> String {
    shells
        .iter()
        .find(|s| s.as_str() == current || shell_name(s) == shell_name(current))
        .cloned()
        .unwrap_or_else(|| current.to_string())
}

/// The preset row: every preset, then "Custom" when the colors match none.
fn preset_kind(theme: &crate::config::ThemeConfig) -> Kind {
    let mut options: Vec<(String, String)> = PRESETS
        .iter()
        .map(|p| (p.name.to_string(), p.name.to_string()))
        .collect();
    let at = preset_of(theme).unwrap_or_else(|| {
        options.push(("Custom".to_string(), "Custom".to_string()));
        options.len() - 1
    });
    Kind::Choice { options, at }
}

fn shape_label(shape: CursorShape) -> &'static str {
    match shape {
        CursorShape::Block => "Block",
        CursorShape::Bar => "Bar",
        CursorShape::Underline => "Underline",
    }
}

/// `ratio` as a whole percent within `min..=max` (1.3 is 130).
fn percent(ratio: f32, min: u32, max: u32) -> u32 {
    ((ratio * 100.0).round().max(0.0) as u32).clamp(min, max)
}

fn theme_options(themes: &[Theme]) -> Vec<(String, String)> {
    std::iter::once(("(default)".to_string(), String::new()))
        .chain(themes.iter().map(|t| (t.name.clone(), t.value.clone())))
        .collect()
}

impl SettingsScreen {
    pub fn new(
        config: &Config,
        shells: &[String],
        fonts: &[String],
        themes: &Themes,
        version: &str,
        config_path: &str,
    ) -> Self {
        let shell = config.resolved_shell();
        let shell_options = shells
            .iter()
            .map(|s| (shell_option_label(s), s.clone()))
            .collect();
        let mut font_options = vec![("System monospace".to_string(), SYSTEM_MONOSPACE.to_string())];
        font_options.extend(
            fonts
                .iter()
                .filter(|name| !name.eq_ignore_ascii_case(SYSTEM_MONOSPACE))
                .map(|name| (name.clone(), name.clone())),
        );
        let font = config.font.family.trim();
        let font = if font.is_empty() {
            SYSTEM_MONOSPACE
        } else {
            font
        };
        let current = |theme: &Option<String>| theme.clone().unwrap_or_default();
        let integration = &config.shell_integration;
        let mac = cfg!(target_os = "macos");
        let rows = vec![
            Row {
                field: Field::Shell,
                label: "Shell",
                // `$SHELL` is a path while the list holds names found on PATH.
                kind: choice(shell_options, &known_shell_value(shells, &shell)),
            },
            Row {
                field: Field::FontFamily,
                label: "Font",
                kind: choice(font_options, font),
            },
            Row {
                field: Field::FontSize,
                label: "Font size",
                kind: Kind::Size(config.font.size),
            },
            Row {
                field: Field::FontStyle,
                label: "Bold text",
                kind: Kind::Toggle(config.font.bold),
            },
            Row {
                field: Field::ZshTheme,
                label: "oh-my-zsh theme",
                kind: choice(theme_options(&themes.zsh), &current(&integration.zsh_theme)),
            },
            Row {
                field: Field::BashTheme,
                label: "oh-my-bash theme",
                kind: choice(
                    theme_options(&themes.bash),
                    &current(&integration.oh_my_bash_theme),
                ),
            },
            Row {
                field: Field::PoshTheme,
                label: "oh-my-posh theme",
                kind: choice(
                    theme_options(&themes.posh),
                    &current(&integration.oh_my_posh_theme),
                ),
            },
            Row {
                field: Field::BackgroundCheck,
                label: "Check at startup",
                kind: Kind::Toggle(config.update.check),
            },
            Row {
                field: Field::CheckNow,
                label: "Check for updates now",
                kind: Kind::Button("Check now"),
            },
            Row {
                field: Field::Scrollback,
                label: "Scrollback",
                kind: Kind::Count {
                    value: config.scrollback.min(MAX_SCROLLBACK as usize) as u32,
                    step: 1000,
                    min: 0,
                    max: MAX_SCROLLBACK,
                    unit: "lines",
                },
            },
            Row {
                field: Field::WindowTitle,
                label: "Title",
                kind: Kind::Text(config.window.title.clone()),
            },
            Row {
                field: Field::WindowWidth,
                label: "Width",
                kind: Kind::Count {
                    value: config.window.width,
                    step: 40,
                    min: 320,
                    max: 7680,
                    unit: "px",
                },
            },
            Row {
                field: Field::WindowHeight,
                label: "Height",
                kind: Kind::Count {
                    value: config.window.height,
                    step: 40,
                    min: 200,
                    max: 4320,
                    unit: "px",
                },
            },
            Row {
                field: Field::LineHeight,
                label: "Line height",
                kind: Kind::Count {
                    value: percent(config.font.line_height, 100, 200),
                    step: 5,
                    min: 100,
                    max: 200,
                    unit: "%",
                },
            },
            Row {
                field: Field::Ligatures,
                label: "Ligatures",
                kind: Kind::Toggle(config.font.ligatures),
            },
            Row {
                field: Field::CursorShape,
                label: "Shape",
                kind: choice(
                    CursorShape::ALL
                        .iter()
                        .map(|s| (shape_label(*s).to_string(), s.name().to_string()))
                        .collect(),
                    config.cursor.shape.name(),
                ),
            },
            Row {
                field: Field::CursorBlink,
                label: "Blink",
                kind: Kind::Toggle(config.cursor.blink),
            },
            Row {
                field: Field::Opacity,
                label: "Opacity",
                kind: Kind::Count {
                    value: percent(config.window.opacity, 30, 100),
                    step: 5,
                    min: 30,
                    max: 100,
                    unit: "%",
                },
            },
            Row {
                field: Field::ColorPreset,
                label: "Preset",
                kind: preset_kind(&config.theme),
            },
        ];
        let mut rows = rows;
        rows.push(Row {
            field: Field::ResetShortcuts,
            label: "Shortcuts",
            kind: Kind::Button("Reset all"),
        });
        rows.extend(Command::ALL.iter().map(|command| Row {
            field: Field::Shortcut(*command),
            // "Close pane (the last pane...)": the part before the detail.
            label: command.describe().split(" (").next().unwrap_or_default(),
            kind: Kind::Shortcut,
        }));
        rows.extend(ThemeKey::ALL.iter().map(|key| Row {
            field: Field::Color(*key),
            label: key.label(),
            kind: Kind::Color(config.theme.get(*key).to_string()),
        }));
        Self {
            rows,
            selected: 0,
            editing: None,
            notice: String::new(),
            capturing: None,
            keymap: Keymap::new(mac, &config.keys).0,
            overrides: config.keys.clone(),
            version: version.to_string(),
            config_path: config_path.to_string(),
        }
    }

    /// Add the "Default terminal" row, set to `current`. Only offered where the
    /// system can do it, so it is added on request rather than always.
    pub fn with_default_terminal(mut self, current: bool) -> Self {
        self.rows.push(Row {
            field: Field::DefaultTerminal,
            label: "Default terminal",
            kind: Kind::Toggle(current),
        });
        self
    }

    /// Drop the "Opacity" row, for a system that cannot draw a see-through
    /// window: a control that does nothing is worse than none.
    pub fn without_opacity(mut self) -> Self {
        self.rows.retain(|row| row.field != Field::Opacity);
        self
    }

    /// Whether a text row is being typed into or a shortcut is waiting for its
    /// keys, so the window must not use keys as commands.
    pub fn is_busy(&self) -> bool {
        self.editing.is_some() || self.capturing.is_some()
    }

    /// Whether a shortcut row is waiting for a key press.
    pub fn is_capturing(&self) -> bool {
        self.capturing.is_some()
    }

    fn rebuild_keymap(&mut self) {
        self.keymap = Keymap::new(cfg!(target_os = "macos"), &self.overrides).0;
    }

    /// The key press `chord` for the shortcut being captured. A chord that
    /// cannot be a shortcut, or is another command's, is refused with a notice
    /// and the row keeps waiting.
    pub fn capture(&mut self, chord: Chord) -> SettingsAction {
        let Some(index) = self.capturing else {
            return SettingsAction::None;
        };
        let Field::Shortcut(command) = self.rows[index].field else {
            return SettingsAction::None;
        };
        let text = chord.display(self.keymap.is_mac());
        if let Err(why) = Chord::parse(&text) {
            self.notice = format!("{text} cannot be a shortcut: {why}.");
            return SettingsAction::None;
        }
        if let Some(other) = self.keymap.lookup(&chord).filter(|c| *c != command) {
            self.notice = format!("{text} is already used by \"{}\".", other.describe());
            return SettingsAction::None;
        }
        self.bind(command, Some(text))
    }

    fn bind(&mut self, command: Command, chord: Option<String>) -> SettingsAction {
        self.capturing = None;
        let written = chord.clone().unwrap_or_else(|| "none".to_string());
        self.overrides
            .insert(command.name().to_string(), KeyBinding::One(written));
        self.rebuild_keymap();
        self.notice = match &chord {
            Some(text) => format!("{} is now {text}.", command.describe()),
            None => format!("{} has no shortcut now.", command.describe()),
        };
        SettingsAction::Save(Change::Shortcut { command, chord })
    }

    /// Whether a text row is being typed into, so keys are letters, not commands.
    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Show `text` under the list, such as the result of the last save.
    pub fn set_notice(&mut self, text: &str) {
        self.notice = text.to_string();
    }

    /// The settings on `page`, in display order.
    pub fn rows_on(&self, page: Page) -> Vec<RowView> {
        let mut rows: Vec<RowView> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.field.page() == page)
            .map(|(index, row)| RowView {
                index,
                label: row.label,
                control: self.control_of(index),
                selected: index == self.selected,
            })
            .collect();
        rows.sort_by_key(|view| self.rows[view.index].field.order());
        rows
    }

    /// Set the color row `index` to `text` (`#rrggbb`), as if it were typed.
    pub fn paint_row(&mut self, index: usize, text: &str) -> SettingsAction {
        match self.rows.get(index).map(|row| (row.field, &row.kind)) {
            Some((Field::Color(key), Kind::Color(_))) if !self.is_busy() => {
                self.selected = index;
                self.commit_color(key, text)
            }
            _ => SettingsAction::None,
        }
    }

    /// The values of a choice row, as labels, and the one in use.
    pub fn choices(&self, index: usize) -> Option<(Vec<String>, usize)> {
        match &self.rows.get(index)?.kind {
            Kind::Choice { options, at } => Some((
                options.iter().map(|(label, _)| label.clone()).collect(),
                *at,
            )),
            _ => None,
        }
    }

    /// Pick the value at `option` on a choice row. A value already in use or a
    /// row that is not a plain choice does nothing.
    pub fn pick(&mut self, index: usize, option: usize) -> SettingsAction {
        let Some(row) = self.rows.get_mut(index) else {
            return SettingsAction::None;
        };
        if row.field == Field::ColorPreset {
            return SettingsAction::None;
        }
        let field = row.field;
        let value = match &mut row.kind {
            Kind::Choice { options, at } if option < options.len() && option != *at => {
                *at = option;
                options[option].1.clone()
            }
            _ => return SettingsAction::None,
        };
        self.selected = index;
        SettingsAction::Save(choice_change(field, value))
    }

    fn control_of(&self, index: usize) -> Control {
        match &self.rows[index].kind {
            Kind::Toggle(on) => Control::Toggle(*on),
            Kind::Choice { options, at } => Control::Choice {
                label: options[*at].0.clone(),
                count: options.len(),
                list: options.len() > LIST_FROM && self.rows[index].field != Field::ColorPreset,
            },
            Kind::Text(text) => Control::Text {
                text: match (&self.editing, index == self.selected) {
                    (Some(buffer), true) => buffer.clone(),
                    _ => text.clone(),
                },
                editing: self.editing.is_some() && index == self.selected,
            },
            Kind::Size(size) => Control::Size(*size),
            Kind::Count { value, unit, .. } => Control::Count {
                value: *value,
                unit,
            },
            Kind::Button(caption) => Control::Button(caption),
            Kind::Shortcut => {
                let Field::Shortcut(command) = self.rows[index].field else {
                    return Control::Shortcut {
                        keys: String::new(),
                        custom: false,
                        capturing: false,
                    };
                };
                Control::Shortcut {
                    keys: self.keymap.keys_text(command),
                    custom: self.overrides.contains_key(command.name()),
                    capturing: self.capturing == Some(index),
                }
            }
            Kind::Color(value) => Control::Color {
                value: match (&self.editing, index == self.selected) {
                    (Some(buffer), true) => buffer.clone(),
                    _ => value.clone(),
                },
                editing: self.editing.is_some() && index == self.selected,
            },
        }
    }

    /// Make row `index` the selected one (ignored while typing into a row).
    pub fn select(&mut self, index: usize) {
        if !self.is_busy() && index < self.rows.len() {
            self.selected = index;
        }
    }

    /// Use row `index` as a click on it does: toggle, cycle a choice forward,
    /// start editing text or press the button.
    pub fn activate_row(&mut self, index: usize) -> SettingsAction {
        if self.is_busy() || index >= self.rows.len() {
            return SettingsAction::None;
        }
        self.selected = index;
        self.activate()
    }

    /// Move row `index` one step (`-1` or `1`): previous or next choice, a
    /// point smaller or larger, or a toggle flip.
    pub fn adjust_row(&mut self, index: usize, direction: i32) -> SettingsAction {
        if self.is_busy() || index >= self.rows.len() {
            return SettingsAction::None;
        }
        self.selected = index;
        self.step(direction)
    }

    /// The version line and the settings file path, for the About page.
    pub fn about(&self) -> (String, String) {
        (format!("myTerm {}", self.version), self.config_path.clone())
    }

    /// The line shown after the last save.
    pub fn notice(&self) -> &str {
        &self.notice
    }

    pub fn press(&mut self, key: SettingsKey) -> SettingsAction {
        if let Some(index) = self.capturing {
            return match (key, self.rows[index].field) {
                (SettingsKey::Escape, _) => {
                    self.capturing = None;
                    self.notice.clear();
                    SettingsAction::None
                }
                (SettingsKey::Backspace, Field::Shortcut(command)) => self.bind(command, None),
                _ => SettingsAction::None,
            };
        }
        if let Some(buffer) = self.editing.as_mut() {
            return match key {
                SettingsKey::Char(c) if !c.is_control() => {
                    buffer.push(c);
                    SettingsAction::None
                }
                SettingsKey::Backspace => {
                    buffer.pop();
                    SettingsAction::None
                }
                SettingsKey::Enter => {
                    let text = self.editing.take().unwrap_or_default();
                    self.commit_text(text)
                }
                SettingsKey::Escape => {
                    self.editing = None;
                    SettingsAction::None
                }
                _ => SettingsAction::None,
            };
        }
        match key {
            SettingsKey::Up => {
                self.selected = (self.selected + self.rows.len() - 1) % self.rows.len();
                SettingsAction::None
            }
            SettingsKey::Down => {
                self.selected = (self.selected + 1) % self.rows.len();
                SettingsAction::None
            }
            SettingsKey::Left => self.step(-1),
            SettingsKey::Right => self.step(1),
            SettingsKey::Enter => self.activate(),
            SettingsKey::Escape => SettingsAction::Close,
            SettingsKey::Backspace | SettingsKey::Char(_) => SettingsAction::None,
        }
    }

    fn commit_text(&mut self, text: String) -> SettingsAction {
        let text = text.trim().to_string();
        if let Field::Color(key) = self.rows[self.selected].field {
            return self.commit_color(key, &text);
        }
        let row = &mut self.rows[self.selected];
        if text.is_empty() {
            return SettingsAction::None;
        }
        match row.field {
            Field::WindowTitle => {
                row.kind = Kind::Text(text.clone());
                SettingsAction::Save(Change::WindowTitle(text))
            }
            _ => SettingsAction::None,
        }
    }

    fn commit_color(&mut self, key: ThemeKey, text: &str) -> SettingsAction {
        let value = if text.is_empty() && key.may_be_empty() {
            String::new()
        } else if let Some(hex) = normalize_hex(text) {
            hex
        } else {
            self.notice = "Not a color: write it like #89b4fa.".to_string();
            return SettingsAction::None;
        };
        self.set_color(key, value.clone());
        SettingsAction::Save(Change::Colors(vec![(key, value)]))
    }

    fn set_color(&mut self, key: ThemeKey, value: String) {
        if let Some(row) = self.rows.iter_mut().find(|r| r.field == Field::Color(key)) {
            row.kind = Kind::Color(value);
        }
        self.refresh_preset();
    }

    /// Point the preset row at the preset the color rows now spell out, or at
    /// "Custom".
    fn refresh_preset(&mut self) {
        let mut theme = crate::config::ThemeConfig::default();
        for row in &self.rows {
            if let (Field::Color(key), Kind::Color(value)) = (row.field, &row.kind) {
                theme.set(key, value.clone());
            }
        }
        if let Some(row) = self.rows.iter_mut().find(|r| r.field == Field::ColorPreset) {
            row.kind = preset_kind(&theme);
        }
    }

    /// Left/Right on the preset row: apply the next or previous preset to all
    /// the colors. "Custom" is only shown, never chosen.
    fn step_preset(&mut self, direction: i32) -> SettingsAction {
        let current = match self.rows.iter().find(|r| r.field == Field::ColorPreset) {
            Some(Row {
                kind: Kind::Choice { at, .. },
                ..
            }) => *at as i32,
            _ => return SettingsAction::None,
        };
        let len = PRESETS.len() as i32;
        // From "Custom" (past the end) the first step lands on a real preset.
        let next = if current >= len {
            if direction > 0 {
                0
            } else {
                len - 1
            }
        } else {
            (current + direction).rem_euclid(len)
        };
        let preset = &PRESETS[next as usize];
        let colors: Vec<(ThemeKey, String)> = ThemeKey::ALL
            .iter()
            .map(|key| (*key, preset.color(*key).to_string()))
            .collect();
        for (key, value) in &colors {
            if let Some(row) = self.rows.iter_mut().find(|r| r.field == Field::Color(*key)) {
                row.kind = Kind::Color(value.clone());
            }
        }
        self.refresh_preset();
        SettingsAction::Save(Change::Colors(colors))
    }

    /// Enter on the selected row.
    fn activate(&mut self) -> SettingsAction {
        match &self.rows[self.selected].kind {
            Kind::Text(current) => {
                self.editing = Some(current.clone());
                SettingsAction::None
            }
            Kind::Color(current) => {
                self.editing = Some(current.clone());
                SettingsAction::None
            }
            Kind::Button(_) if self.rows[self.selected].field == Field::ResetShortcuts => {
                self.overrides.clear();
                self.rebuild_keymap();
                self.notice = "Every shortcut is back to its default.".to_string();
                SettingsAction::Save(Change::ResetShortcuts)
            }
            Kind::Button(_) => SettingsAction::CheckUpdates,
            Kind::Shortcut => {
                self.capturing = Some(self.selected);
                self.notice =
                    "Press the new shortcut. Backspace removes it, Esc cancels.".to_string();
                SettingsAction::None
            }
            Kind::Choice { .. } | Kind::Toggle(_) | Kind::Size(_) | Kind::Count { .. } => {
                self.step(1)
            }
        }
    }

    /// Left (`-1`) or Right (`1`) on the selected row.
    fn step(&mut self, direction: i32) -> SettingsAction {
        if self.rows[self.selected].field == Field::ColorPreset {
            return self.step_preset(direction);
        }
        let row = &mut self.rows[self.selected];
        match (&mut row.kind, row.field) {
            (Kind::Choice { options, at }, field) => {
                if options.len() < 2 {
                    return SettingsAction::None;
                }
                let len = options.len() as i32;
                *at = (*at as i32 + direction).rem_euclid(len) as usize;
                SettingsAction::Save(choice_change(field, options[*at].1.clone()))
            }
            (
                Kind::Count {
                    value,
                    step,
                    min,
                    max,
                    ..
                },
                field,
            ) => {
                let moved = (*value as i64 + direction as i64 * *step as i64)
                    .clamp(*min as i64, *max as i64) as u32;
                *value = moved;
                SettingsAction::Save(match field {
                    Field::Scrollback => Change::Scrollback(moved),
                    Field::WindowWidth => Change::WindowWidth(moved),
                    Field::LineHeight => Change::LineHeight(moved),
                    Field::Opacity => Change::Opacity(moved),
                    _ => Change::WindowHeight(moved),
                })
            }
            (Kind::Size(size), _) => {
                *size = (*size + direction as f32).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
                SettingsAction::Save(Change::FontSize(*size))
            }
            (Kind::Toggle(on), field) => {
                *on = !*on;
                SettingsAction::Save(match field {
                    Field::FontStyle => Change::FontBold(*on),
                    Field::DefaultTerminal => Change::DefaultTerminal(*on),
                    Field::CursorBlink => Change::CursorBlink(*on),
                    Field::Ligatures => Change::Ligatures(*on),
                    _ => Change::UpdateCheck(*on),
                })
            }
            _ => SettingsAction::None,
        }
    }
}

fn shell_name(shell: &str) -> &str {
    let name = shell.rsplit(['/', '\\']).next().unwrap_or(shell);
    name.strip_suffix(".exe").unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(name: &str) -> Theme {
        Theme {
            name: name.into(),
            value: format!("/t/{name}"),
        }
    }

    fn screen() -> SettingsScreen {
        let themes = Themes {
            zsh: vec![theme("agnoster"), theme("robbyrussell")],
            bash: vec![],
            posh: vec![theme("night")],
        };
        let shells = ["/bin/zsh".to_string(), "/bin/bash".to_string()];
        let config = Config {
            shell: Some("/bin/zsh".into()),
            ..Config::default()
        };
        SettingsScreen::new(
            &config,
            &shells,
            &["Fira Code".to_string(), "JetBrains Mono".to_string()],
            &themes,
            "0.5.0",
            "/home/u/.config/myterm/config.toml",
        )
    }

    #[test]
    fn the_default_terminal_row_exists_only_when_asked_for() {
        let labels = |s: &SettingsScreen| {
            s.rows_on(Page::Terminal)
                .iter()
                .any(|r| r.label == "Default terminal")
        };
        assert!(!labels(&screen()));
        assert!(labels(&screen().with_default_terminal(false)));
    }

    #[test]
    fn toggling_the_default_terminal_row_reports_the_new_state() {
        let mut screen = screen().with_default_terminal(false);
        let last = screen.rows.len() - 1;
        screen.selected = last;
        assert_eq!(
            screen.press(SettingsKey::Enter),
            SettingsAction::Save(Change::DefaultTerminal(true))
        );
        assert_eq!(
            screen.press(SettingsKey::Right),
            SettingsAction::Save(Change::DefaultTerminal(false))
        );
    }

    fn go_to(s: &mut SettingsScreen, field: Field) {
        while s.rows[s.selected].field != field {
            s.press(SettingsKey::Down);
        }
    }

    #[test]
    fn the_about_page_reports_the_version_and_the_file() {
        assert_eq!(
            screen().about(),
            (
                "myTerm 0.5.0".to_string(),
                "/home/u/.config/myterm/config.toml".to_string()
            )
        );
    }

    #[test]
    fn right_and_left_cycle_the_shell_and_report_each_save() {
        let mut s = screen();
        assert_eq!(
            s.press(SettingsKey::Right),
            SettingsAction::Save(Change::Shell("/bin/bash".into()))
        );
        assert_eq!(
            s.press(SettingsKey::Right),
            SettingsAction::Save(Change::Shell("/bin/zsh".into()))
        );
        assert_eq!(
            s.press(SettingsKey::Left),
            SettingsAction::Save(Change::Shell("/bin/bash".into()))
        );
    }

    #[test]
    fn the_shell_row_explains_pwsh_and_powershell_but_not_other_shells() {
        let pwsh = shell_option_label(r"C:\Program Files\PowerShell\7\pwsh.exe");
        assert!(pwsh.starts_with("pwsh  "), "{pwsh}");
        assert!(pwsh.contains("PowerShell 7"), "{pwsh}");
        assert!(shell_option_label("powershell").contains("5.1"));
        assert_eq!(shell_option_label("/usr/bin/zsh"), "zsh");
    }

    #[test]
    fn the_current_shell_path_matches_its_name_in_the_list() {
        let config = Config {
            shell: Some("/usr/bin/zsh".into()),
            ..Config::default()
        };
        let shells = ["bash".to_string(), "zsh".to_string()];
        let mut s = SettingsScreen::new(&config, &shells, &[], &Themes::default(), "1", "c");
        assert_eq!(
            s.press(SettingsKey::Right),
            SettingsAction::Save(Change::Shell("bash".into()))
        );
    }

    #[test]
    fn the_font_size_steps_by_one_and_stays_in_range() {
        let mut s = screen();
        go_to(&mut s, Field::FontSize);
        assert_eq!(
            s.press(SettingsKey::Right),
            SettingsAction::Save(Change::FontSize(15.0))
        );
        assert_eq!(
            s.press(SettingsKey::Left),
            SettingsAction::Save(Change::FontSize(14.0))
        );
        for _ in 0..50 {
            s.press(SettingsKey::Left);
        }
        assert_eq!(
            s.press(SettingsKey::Left),
            SettingsAction::Save(Change::FontSize(MIN_FONT_SIZE))
        );
    }

    #[test]
    fn the_font_is_chosen_from_the_installed_fonts_with_the_system_one_first() {
        let mut s = screen();
        let font = s
            .rows_on(Page::Text)
            .into_iter()
            .find(|r| r.label == "Font")
            .unwrap();
        // The config names a font that is not installed: it stays selectable.
        assert!(matches!(&font.control, Control::Choice { count: 4, .. }));
        let (labels, at) = s.choices(font.index).unwrap();
        assert_eq!(
            labels,
            [
                "System monospace",
                "Fira Code",
                "JetBrains Mono",
                "JetBrainsMono Nerd Font"
            ]
        );
        assert_eq!(at, 3);
        assert_eq!(
            s.pick(font.index, 1),
            SettingsAction::Save(Change::FontFamily("Fira Code".into()))
        );
        assert_eq!(
            s.pick(font.index, 0),
            SettingsAction::Save(Change::FontFamily("monospace".into()))
        );
        assert_eq!(
            s.pick(font.index, 0),
            SettingsAction::None,
            "already in use"
        );
        assert_eq!(s.pick(font.index, 99), SettingsAction::None, "out of range");
    }

    #[test]
    fn a_long_choice_is_a_list_and_a_short_one_still_cycles() {
        let fonts: Vec<String> = (0..8).map(|n| format!("Mono {n}")).collect();
        let config = Config::default();
        let mut s = SettingsScreen::new(&config, &[], &fonts, &Themes::default(), "1", "c");
        let font = row_of(&s, Page::Text, "Font");
        assert!(matches!(font.control, Control::Choice { list: true, .. }));
        assert!(matches!(
            row_of(&s, Page::Cursor, "Shape").control,
            Control::Choice { list: false, .. }
        ));
        assert!(matches!(
            row_of(&s, Page::Colors, "Preset").control,
            Control::Choice { list: false, .. }
        ));
        assert_eq!(
            s.pick(row_of(&s, Page::Colors, "Preset").index, 1),
            SettingsAction::None
        );
        let shape = row_of(&s, Page::Cursor, "Shape").index;
        assert_eq!(
            s.pick(shape, 1),
            SettingsAction::Save(Change::CursorShape(CursorShape::Bar))
        );
    }

    #[test]
    fn the_default_font_is_the_system_monospace_entry() {
        let config = Config {
            font: crate::config::FontConfig {
                family: "monospace".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let s = SettingsScreen::new(
            &config,
            &[],
            &["Fira Code".to_string()],
            &Themes::default(),
            "1",
            "c",
        );
        let font = row_of(&s, Page::Text, "Font");
        let (labels, at) = s.choices(font.index).unwrap();
        assert_eq!(labels[at], "System monospace");
    }

    #[test]
    fn escape_cancels_an_edit_and_an_empty_name_is_not_saved() {
        let mut s = screen();
        go_to(&mut s, Field::WindowTitle);
        s.press(SettingsKey::Enter);
        s.press(SettingsKey::Char('x'));
        assert_eq!(s.press(SettingsKey::Escape), SettingsAction::None);
        assert!(!s.is_editing());
        s.press(SettingsKey::Enter);
        for _ in 0..40 {
            s.press(SettingsKey::Backspace);
        }
        assert_eq!(s.press(SettingsKey::Enter), SettingsAction::None);
    }

    #[test]
    fn escape_closes_when_not_editing() {
        assert_eq!(screen().press(SettingsKey::Escape), SettingsAction::Close);
    }

    #[test]
    fn toggles_and_the_update_button_report_their_actions() {
        let mut s = screen();
        go_to(&mut s, Field::FontStyle);
        assert_eq!(
            s.press(SettingsKey::Enter),
            SettingsAction::Save(Change::FontBold(true))
        );
        go_to(&mut s, Field::BackgroundCheck);
        assert_eq!(
            s.press(SettingsKey::Enter),
            SettingsAction::Save(Change::UpdateCheck(false))
        );
        go_to(&mut s, Field::CheckNow);
        assert_eq!(s.press(SettingsKey::Enter), SettingsAction::CheckUpdates);
    }

    #[test]
    fn themes_start_at_default_and_save_an_empty_value_to_clear() {
        let mut s = screen();
        go_to(&mut s, Field::ZshTheme);
        assert_eq!(
            s.press(SettingsKey::Right),
            SettingsAction::Save(Change::ZshTheme("/t/agnoster".into()))
        );
        assert_eq!(
            s.press(SettingsKey::Left),
            SettingsAction::Save(Change::ZshTheme(String::new()))
        );
    }

    #[test]
    fn a_theme_row_without_installed_themes_does_nothing() {
        let mut s = screen();
        go_to(&mut s, Field::BashTheme);
        assert_eq!(s.press(SettingsKey::Right), SettingsAction::None);
        assert!(matches!(
            &s.rows_on(Page::ShellThemes)[1].control,
            Control::Choice { count: 1, .. }
        ));
    }

    #[test]
    fn a_value_written_by_hand_is_kept_as_an_option() {
        let mut config = Config::default();
        config.shell_integration.zsh_theme = Some("my-own".into());
        let s = SettingsScreen::new(&config, &[], &[], &Themes::default(), "0.5.0", "c.toml");
        assert!(matches!(
            &s.rows_on(Page::ShellThemes)[0].control,
            Control::Choice { label, .. } if label == "my-own"
        ));
    }

    #[test]
    fn every_row_belongs_to_exactly_one_page_in_display_order() {
        let screen = screen().with_default_terminal(false);
        let labels = |page| {
            screen
                .rows_on(page)
                .iter()
                .map(|r| r.label)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            labels(Page::Terminal),
            ["Shell", "Default terminal", "Scrollback"]
        );
        assert_eq!(
            labels(Page::Text),
            ["Font", "Font size", "Bold text", "Line height", "Ligatures"]
        );
        assert_eq!(labels(Page::Cursor), ["Shape", "Blink"]);
        assert_eq!(
            labels(Page::Colors),
            [
                "Preset",
                "Text",
                "Background",
                "Cursor",
                "Selection fill",
                "Selection text"
            ]
        );
        assert_eq!(
            labels(Page::Window),
            ["Title", "Width", "Height", "Opacity"]
        );
        let keys = labels(Page::Keys);
        assert_eq!(keys.len(), 1 + Command::ALL.len());
        assert_eq!(&keys[..3], ["Shortcuts", "New tab", "Close pane"]);
        assert_eq!(
            labels(Page::ShellThemes),
            ["oh-my-zsh theme", "oh-my-bash theme", "oh-my-posh theme"]
        );
        assert_eq!(
            labels(Page::Updates),
            ["Check at startup", "Check for updates now"]
        );
        assert!(labels(Page::About).is_empty());
        let total: usize = Page::ALL.iter().map(|p| screen.rows_on(*p).len()).sum();
        assert_eq!(total, 49);
    }

    #[test]
    fn adjusting_and_activating_a_row_by_index_saves_like_the_keys_do() {
        let mut screen = screen();
        let bold = screen.rows_on(Page::Text)[2].index;
        assert_eq!(
            screen.activate_row(bold),
            SettingsAction::Save(Change::FontBold(true))
        );
        let size = screen.rows_on(Page::Text)[1].index;
        assert_eq!(
            screen.adjust_row(size, -1),
            SettingsAction::Save(Change::FontSize(13.0))
        );
        assert!(screen.rows_on(Page::Text)[1].selected);
        let title = row_of(&screen, Page::Window, "Title").index;
        assert_eq!(screen.activate_row(title), SettingsAction::None);
        assert!(screen.is_editing(), "a text row starts editing");
        assert_eq!(
            screen.activate_row(bold),
            SettingsAction::None,
            "ignored while typing"
        );
    }

    fn color_value(s: &SettingsScreen, label: &str) -> String {
        match s
            .rows_on(Page::Colors)
            .into_iter()
            .find(|r| r.label == label)
            .map(|r| r.control)
        {
            Some(Control::Color { value, .. }) => value,
            other => panic!("no color row {label:?}: {other:?}"),
        }
    }

    fn row_index(s: &SettingsScreen, label: &str) -> usize {
        s.rows_on(Page::Colors)
            .into_iter()
            .find(|r| r.label == label)
            .map(|r| r.index)
            .unwrap()
    }

    fn type_into(s: &mut SettingsScreen, label: &str, text: &str) -> SettingsAction {
        let index = row_index(s, label);
        assert_eq!(s.activate_row(index), SettingsAction::None);
        for _ in 0..8 {
            s.press(SettingsKey::Backspace);
        }
        for c in text.chars() {
            s.press(SettingsKey::Char(c));
        }
        s.press(SettingsKey::Enter)
    }

    #[test]
    fn a_typed_color_is_normalized_saved_and_shown() {
        let mut s = screen();
        assert_eq!(
            type_into(&mut s, "Background", "1E1E3F"),
            SettingsAction::Save(Change::Colors(vec![(
                ThemeKey::Background,
                "#1e1e3f".into()
            )]))
        );
        assert_eq!(color_value(&s, "Background"), "#1e1e3f");
    }

    #[test]
    fn a_value_that_is_not_a_color_is_refused_with_a_notice() {
        let mut s = screen();
        assert_eq!(type_into(&mut s, "Cursor", "pink"), SettingsAction::None);
        assert_eq!(color_value(&s, "Cursor"), "#f5e0dc", "unchanged");
        assert!(s.notice().contains("#89b4fa"));
        assert_eq!(
            type_into(&mut s, "Text", ""),
            SettingsAction::None,
            "empty text is not a color"
        );
    }

    #[test]
    fn only_the_selection_text_can_go_back_to_automatic() {
        let mut s = screen();
        type_into(&mut s, "Selection text", "#000000");
        assert_eq!(
            type_into(&mut s, "Selection text", ""),
            SettingsAction::Save(Change::Colors(vec![(
                ThemeKey::SelectionForeground,
                String::new()
            )]))
        );
        assert_eq!(color_value(&s, "Selection text"), "");
    }

    #[test]
    fn a_preset_sets_every_color_and_editing_one_turns_it_custom() {
        let mut s = screen();
        let preset = row_index(&s, "Preset");
        let SettingsAction::Save(Change::Colors(colors)) = s.adjust_row(preset, 1) else {
            panic!("a preset saves colors");
        };
        assert_eq!(colors.len(), 5, "all of them");
        assert_eq!(color_value(&s, "Background"), PRESETS[1].background);
        assert!(matches!(
            &s.rows_on(Page::Colors)[0].control,
            Control::Choice { label, .. } if label == PRESETS[1].name
        ));
        type_into(&mut s, "Cursor", "#010203");
        assert!(matches!(
            &s.rows_on(Page::Colors)[0].control,
            Control::Choice { label, .. } if label == "Custom"
        ));
        // From "Custom" the next step is a real preset, never "Custom" again.
        s.adjust_row(preset, 1);
        assert!(matches!(
            &s.rows_on(Page::Colors)[0].control,
            Control::Choice { label, .. } if label == PRESETS[0].name
        ));
    }

    fn count_of(s: &SettingsScreen, page: Page, label: &str) -> (usize, u32) {
        let row = s
            .rows_on(page)
            .into_iter()
            .find(|r| r.label == label)
            .unwrap();
        match row.control {
            Control::Count { value, .. } => (row.index, value),
            other => panic!("not a count: {other:?}"),
        }
    }

    #[test]
    fn scrollback_moves_by_a_thousand_and_stays_in_range() {
        let mut s = screen();
        let (index, start) = count_of(&s, Page::Terminal, "Scrollback");
        assert_eq!(start, 10_000, "the default");
        assert_eq!(
            s.adjust_row(index, 1),
            SettingsAction::Save(Change::Scrollback(11_000))
        );
        for _ in 0..200 {
            s.adjust_row(index, 1);
        }
        assert_eq!(count_of(&s, Page::Terminal, "Scrollback").1, MAX_SCROLLBACK);
        for _ in 0..200 {
            s.adjust_row(index, -1);
        }
        assert_eq!(count_of(&s, Page::Terminal, "Scrollback").1, 0);
        assert_eq!(
            s.activate_row(index),
            SettingsAction::Save(Change::Scrollback(1000)),
            "a click moves it forward"
        );
    }

    #[test]
    fn the_window_size_steps_by_forty_within_limits() {
        let mut s = screen();
        let (width, w) = count_of(&s, Page::Window, "Width");
        let (height, h) = count_of(&s, Page::Window, "Height");
        assert_eq!(
            s.adjust_row(width, 1),
            SettingsAction::Save(Change::WindowWidth(w + 40))
        );
        assert_eq!(
            s.adjust_row(height, -1),
            SettingsAction::Save(Change::WindowHeight(h - 40))
        );
        for _ in 0..500 {
            s.adjust_row(height, -1);
        }
        assert_eq!(count_of(&s, Page::Window, "Height").1, 200);
    }

    #[test]
    fn the_window_title_is_typed_and_an_empty_one_is_not_saved() {
        let mut s = screen();
        let title = s.rows_on(Page::Window)[0].index;
        assert_eq!(s.activate_row(title), SettingsAction::None);
        for _ in 0..20 {
            s.press(SettingsKey::Backspace);
        }
        assert_eq!(s.press(SettingsKey::Enter), SettingsAction::None, "empty");
        s.activate_row(title);
        for _ in 0..20 {
            s.press(SettingsKey::Backspace);
        }
        for c in "work".chars() {
            s.press(SettingsKey::Char(c));
        }
        assert_eq!(
            s.press(SettingsKey::Enter),
            SettingsAction::Save(Change::WindowTitle("work".into()))
        );
    }

    #[cfg(not(target_os = "macos"))]
    fn shortcut_row(s: &SettingsScreen, label: &str) -> (usize, String, bool, bool) {
        let row = s
            .rows_on(Page::Keys)
            .into_iter()
            .find(|r| r.label == label)
            .unwrap();
        match row.control {
            Control::Shortcut {
                keys,
                custom,
                capturing,
            } => (row.index, keys, custom, capturing),
            other => panic!("not a shortcut: {other:?}"),
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn chord(text: &str) -> Chord {
        Chord::parse(text).unwrap()
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_shortcut_is_captured_saved_and_shown_as_custom() {
        let mut s = screen();
        let (index, keys, custom, _) = shortcut_row(&s, "New tab");
        assert_eq!((keys.as_str(), custom), ("Ctrl+Shift+T", false));
        assert_eq!(s.activate_row(index), SettingsAction::None);
        assert!(s.is_capturing() && s.is_busy());
        assert_eq!(
            s.capture(chord("Ctrl+Alt+N")),
            SettingsAction::Save(Change::Shortcut {
                command: Command::NewTab,
                chord: Some("Ctrl+Alt+N".into())
            })
        );
        assert!(!s.is_capturing());
        let (_, keys, custom, capturing) = shortcut_row(&s, "New tab");
        assert_eq!(
            (keys.as_str(), custom, capturing),
            ("Ctrl+Alt+N", true, false)
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_chord_used_by_another_command_or_unusable_is_refused_and_the_row_keeps_waiting() {
        let mut s = screen();
        let (index, ..) = shortcut_row(&s, "New tab");
        s.activate_row(index);
        assert_eq!(s.capture(chord("Ctrl+Shift+W")), SettingsAction::None);
        assert!(s.notice().contains("already used") && s.notice().contains("Close pane"));
        assert!(s.is_capturing());
        let bare = Chord::of_press(false, false, false, false, crate::keymap::Key::Char('a'));
        assert_eq!(s.capture(bare), SettingsAction::None);
        assert!(s.notice().contains("cannot be a shortcut"));
        assert!(s.is_capturing());
        assert_eq!(shortcut_row(&s, "New tab").1, "Ctrl+Shift+T", "unchanged");
        // Its own chord is fine: nothing else uses it.
        assert!(matches!(
            s.capture(chord("Ctrl+Shift+T")),
            SettingsAction::Save(_)
        ));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn backspace_unbinds_escape_cancels_and_reset_restores_every_default() {
        let mut s = screen();
        let (index, ..) = shortcut_row(&s, "Paste");
        s.activate_row(index);
        assert_eq!(s.press(SettingsKey::Escape), SettingsAction::None);
        assert!(!s.is_capturing());
        assert_eq!(shortcut_row(&s, "Paste").1, "Ctrl+Shift+V");
        s.activate_row(index);
        assert_eq!(
            s.press(SettingsKey::Backspace),
            SettingsAction::Save(Change::Shortcut {
                command: Command::Paste,
                chord: None
            })
        );
        let (_, keys, custom, _) = shortcut_row(&s, "Paste");
        assert_eq!((keys.as_str(), custom), ("unbound", true));
        let (reset, ..) = {
            let row = s
                .rows_on(Page::Keys)
                .into_iter()
                .find(|r| r.label == "Shortcuts")
                .unwrap();
            (row.index,)
        };
        assert_eq!(
            s.activate_row(reset),
            SettingsAction::Save(Change::ResetShortcuts)
        );
        let (_, keys, custom, _) = shortcut_row(&s, "Paste");
        assert_eq!((keys.as_str(), custom), ("Ctrl+Shift+V", false));
    }

    fn row_of(s: &SettingsScreen, page: Page, label: &str) -> RowView {
        s.rows_on(page)
            .into_iter()
            .find(|r| r.label == label)
            .unwrap()
    }

    #[test]
    fn the_cursor_shape_cycles_through_the_three_shapes_and_blink_toggles() {
        let mut s = screen();
        let shape = row_of(&s, Page::Cursor, "Shape");
        assert!(
            matches!(&shape.control, Control::Choice { label, count: 3, .. } if label == "Block")
        );
        assert_eq!(
            s.adjust_row(shape.index, 1),
            SettingsAction::Save(Change::CursorShape(CursorShape::Bar))
        );
        assert_eq!(
            s.adjust_row(shape.index, 1),
            SettingsAction::Save(Change::CursorShape(CursorShape::Underline))
        );
        assert_eq!(
            s.adjust_row(shape.index, 1),
            SettingsAction::Save(Change::CursorShape(CursorShape::Block)),
            "it wraps around"
        );
        let blink = row_of(&s, Page::Cursor, "Blink");
        assert_eq!(blink.control, Control::Toggle(false));
        assert_eq!(
            s.activate_row(blink.index),
            SettingsAction::Save(Change::CursorBlink(true))
        );
    }

    #[test]
    fn line_height_moves_by_five_percent_in_range_and_ligatures_toggle() {
        let mut s = screen();
        let (index, start) = count_of(&s, Page::Text, "Line height");
        assert_eq!(start, 130, "the default of 1.3");
        assert_eq!(
            s.adjust_row(index, 1),
            SettingsAction::Save(Change::LineHeight(135))
        );
        for _ in 0..50 {
            s.adjust_row(index, -1);
        }
        assert_eq!(count_of(&s, Page::Text, "Line height").1, 100);
        for _ in 0..50 {
            s.adjust_row(index, 1);
        }
        assert_eq!(count_of(&s, Page::Text, "Line height").1, 200);
        let ligatures = row_of(&s, Page::Text, "Ligatures");
        assert_eq!(ligatures.control, Control::Toggle(true), "on by default");
        assert_eq!(
            s.activate_row(ligatures.index),
            SettingsAction::Save(Change::Ligatures(false))
        );
    }

    #[test]
    fn opacity_can_be_left_out_and_the_other_window_rows_stay() {
        let config = Config::default();
        let screen = |without: bool| {
            let s = SettingsScreen::new(&config, &[], &[], &Themes::default(), "1", "c");
            let s = if without { s.without_opacity() } else { s };
            s.rows_on(Page::Window)
                .into_iter()
                .map(|r| r.label)
                .collect::<Vec<_>>()
        };
        assert!(screen(false).contains(&"Opacity"));
        assert_eq!(screen(true), ["Title", "Width", "Height"]);
    }

    #[test]
    fn opacity_moves_by_five_percent_between_thirty_and_a_hundred() {
        let mut s = screen();
        let (index, start) = count_of(&s, Page::Window, "Opacity");
        assert_eq!(start, 100);
        assert_eq!(
            s.adjust_row(index, -1),
            SettingsAction::Save(Change::Opacity(95))
        );
        for _ in 0..50 {
            s.adjust_row(index, -1);
        }
        assert_eq!(count_of(&s, Page::Window, "Opacity").1, 30);
        s.adjust_row(index, 1);
        for _ in 0..50 {
            s.adjust_row(index, 1);
        }
        assert_eq!(count_of(&s, Page::Window, "Opacity").1, 100);
    }

    #[test]
    fn settings_written_by_hand_outside_the_range_start_inside_it() {
        let mut config = Config::default();
        config.font.line_height = 9.0;
        config.window.opacity = 0.0;
        let s = SettingsScreen::new(&config, &[], &[], &Themes::default(), "1", "c.toml");
        assert_eq!(count_of(&s, Page::Text, "Line height").1, 200);
        assert_eq!(count_of(&s, Page::Window, "Opacity").1, 30);
    }

    #[test]
    fn the_notice_is_kept_until_replaced() {
        let mut s = screen();
        assert_eq!(s.notice(), "");
        s.set_notice("Saved.");
        assert_eq!(s.notice(), "Saved.");
    }

    #[test]
    fn painting_a_color_row_saves_it_and_shows_it() {
        let mut s = screen();
        let index = s
            .rows_on(Page::Colors)
            .into_iter()
            .find(|r| r.label == "Text")
            .unwrap()
            .index;
        let action = s.paint_row(index, "#112233");
        assert!(matches!(action, SettingsAction::Save(_)));
        assert_eq!(color_value(&s, "Text"), "#112233");
        assert_eq!(s.paint_row(0, "#112233"), SettingsAction::None);
    }
}
