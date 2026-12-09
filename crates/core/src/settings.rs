//! The settings screen: edit the configuration without opening `config.toml`.
//!
//! Like the other overlays it is a plain state machine that draws into a
//! [`Grid`]. The application feeds it keys (or a click on a row) and saves
//! whatever [`SettingsAction::Save`] reports.

use crate::config::Config;
use crate::themes::Theme;

/// Smallest and largest font size the screen offers, in points.
pub const MIN_FONT_SIZE: f32 = 8.0;
pub const MAX_FONT_SIZE: f32 = 40.0;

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
    Toggle(bool),
    Button,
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
    ShellThemes,
    Updates,
    About,
}

impl Page {
    /// Every page, in sidebar order.
    pub const ALL: [Page; 4] = [
        Page::Terminal,
        Page::ShellThemes,
        Page::Updates,
        Page::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Terminal => "Terminal",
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
    Choice {
        label: String,
        count: usize,
    },
    /// Free text; `editing` while the user is typing into it.
    Text {
        text: String,
        editing: bool,
    },
    Size(f32),
    Button,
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
            Field::Shell
            | Field::FontFamily
            | Field::FontSize
            | Field::FontStyle
            | Field::DefaultTerminal => Page::Terminal,
            Field::ZshTheme | Field::BashTheme | Field::PoshTheme => Page::ShellThemes,
            Field::BackgroundCheck | Field::CheckNow => Page::Updates,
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
    version: String,
    config_path: String,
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

/// The entry of `shells` that is the same program as `current`, else `current`.
fn known_shell_value(shells: &[String], current: &str) -> String {
    shells
        .iter()
        .find(|s| s.as_str() == current || shell_name(s) == shell_name(current))
        .cloned()
        .unwrap_or_else(|| current.to_string())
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
        themes: &Themes,
        version: &str,
        config_path: &str,
    ) -> Self {
        let shell = config.resolved_shell();
        let shell_options = shells
            .iter()
            .map(|s| (shell_name(s).to_string(), s.clone()))
            .collect();
        let current = |theme: &Option<String>| theme.clone().unwrap_or_default();
        let integration = &config.shell_integration;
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
                kind: Kind::Text(config.font.family.clone()),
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
                kind: Kind::Button,
            },
        ];
        Self {
            rows,
            selected: 0,
            editing: None,
            notice: String::new(),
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
        let order = |field: Field| match field {
            Field::Shell => 0,
            Field::FontFamily => 1,
            Field::FontSize => 2,
            Field::FontStyle => 3,
            Field::DefaultTerminal => 4,
            Field::ZshTheme => 5,
            Field::BashTheme => 6,
            Field::PoshTheme => 7,
            Field::BackgroundCheck => 8,
            Field::CheckNow => 9,
        };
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
        rows.sort_by_key(|view| order(self.rows[view.index].field));
        rows
    }

    fn control_of(&self, index: usize) -> Control {
        match &self.rows[index].kind {
            Kind::Toggle(on) => Control::Toggle(*on),
            Kind::Choice { options, at } => Control::Choice {
                label: options[*at].0.clone(),
                count: options.len(),
            },
            Kind::Text(text) => Control::Text {
                text: match (&self.editing, index == self.selected) {
                    (Some(buffer), true) => buffer.clone(),
                    _ => text.clone(),
                },
                editing: self.editing.is_some() && index == self.selected,
            },
            Kind::Size(size) => Control::Size(*size),
            Kind::Button => Control::Button,
        }
    }

    /// Make row `index` the selected one (ignored while typing into a row).
    pub fn select(&mut self, index: usize) {
        if self.editing.is_none() && index < self.rows.len() {
            self.selected = index;
        }
    }

    /// Use row `index` as a click on it does: toggle, cycle a choice forward,
    /// start editing text or press the button.
    pub fn activate_row(&mut self, index: usize) -> SettingsAction {
        if self.editing.is_some() || index >= self.rows.len() {
            return SettingsAction::None;
        }
        self.selected = index;
        self.activate()
    }

    /// Move row `index` one step (`-1` or `1`): previous or next choice, a
    /// point smaller or larger, or a toggle flip.
    pub fn adjust_row(&mut self, index: usize, direction: i32) -> SettingsAction {
        if self.editing.is_some() || index >= self.rows.len() {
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
        let row = &mut self.rows[self.selected];
        if text.is_empty() {
            return SettingsAction::None;
        }
        match row.field {
            Field::FontFamily => {
                row.kind = Kind::Text(text.clone());
                SettingsAction::Save(Change::FontFamily(text))
            }
            _ => SettingsAction::None,
        }
    }

    /// Enter on the selected row.
    fn activate(&mut self) -> SettingsAction {
        match &self.rows[self.selected].kind {
            Kind::Text(current) => {
                self.editing = Some(current.clone());
                SettingsAction::None
            }
            Kind::Button => SettingsAction::CheckUpdates,
            Kind::Choice { .. } | Kind::Toggle(_) | Kind::Size(_) => self.step(1),
        }
    }

    /// Left (`-1`) or Right (`1`) on the selected row.
    fn step(&mut self, direction: i32) -> SettingsAction {
        let row = &mut self.rows[self.selected];
        match (&mut row.kind, row.field) {
            (Kind::Choice { options, at }, field) => {
                if options.len() < 2 {
                    return SettingsAction::None;
                }
                let len = options.len() as i32;
                *at = (*at as i32 + direction).rem_euclid(len) as usize;
                let value = options[*at].1.clone();
                SettingsAction::Save(match field {
                    Field::Shell => Change::Shell(value),
                    Field::ZshTheme => Change::ZshTheme(value),
                    Field::BashTheme => Change::BashTheme(value),
                    _ => Change::PoshTheme(value),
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
    fn the_current_shell_path_matches_its_name_in_the_list() {
        let config = Config {
            shell: Some("/usr/bin/zsh".into()),
            ..Config::default()
        };
        let shells = ["bash".to_string(), "zsh".to_string()];
        let mut s = SettingsScreen::new(&config, &shells, &Themes::default(), "1", "c");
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
    fn the_font_family_is_typed_then_saved_with_enter() {
        let mut s = screen();
        go_to(&mut s, Field::FontFamily);
        assert_eq!(s.press(SettingsKey::Enter), SettingsAction::None);
        assert!(s.is_editing());
        for _ in 0.."JetBrainsMono Nerd Font".len() {
            s.press(SettingsKey::Backspace);
        }
        for c in "Fira Code".chars() {
            s.press(SettingsKey::Char(c));
        }
        assert!(matches!(
            &s.rows_on(Page::Terminal)[1].control,
            Control::Text { text, editing: true } if text == "Fira Code"
        ));
        assert_eq!(
            s.press(SettingsKey::Enter),
            SettingsAction::Save(Change::FontFamily("Fira Code".into()))
        );
        assert!(!s.is_editing());
    }

    #[test]
    fn escape_cancels_an_edit_and_an_empty_name_is_not_saved() {
        let mut s = screen();
        go_to(&mut s, Field::FontFamily);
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
        let s = SettingsScreen::new(&config, &[], &Themes::default(), "0.5.0", "c.toml");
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
            [
                "Shell",
                "Font",
                "Font size",
                "Bold text",
                "Default terminal"
            ]
        );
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
        assert_eq!(total, 10);
    }

    #[test]
    fn adjusting_and_activating_a_row_by_index_saves_like_the_keys_do() {
        let mut screen = screen();
        let bold = screen.rows_on(Page::Terminal)[3].index;
        assert_eq!(
            screen.activate_row(bold),
            SettingsAction::Save(Change::FontBold(true))
        );
        let size = screen.rows_on(Page::Terminal)[2].index;
        assert_eq!(
            screen.adjust_row(size, -1),
            SettingsAction::Save(Change::FontSize(13.0))
        );
        assert!(screen.rows_on(Page::Terminal)[2].selected);
        let font = screen.rows_on(Page::Terminal)[1].index;
        assert_eq!(screen.activate_row(font), SettingsAction::None);
        assert!(screen.is_editing(), "a text row starts editing");
        assert_eq!(
            screen.activate_row(bold),
            SettingsAction::None,
            "ignored while typing"
        );
    }

    #[test]
    fn the_notice_is_kept_until_replaced() {
        let mut s = screen();
        assert_eq!(s.notice(), "");
        s.set_notice("Saved.");
        assert_eq!(s.notice(), "Saved.");
    }
}
