//! The interactive installer: a small state machine plus its drawing.

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Alignment, Constraint, Layout};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Padding, Paragraph, Wrap};
use ratatui::Frame;

use crate::cli;
use crate::payload::PayloadError;
use crate::plan::{self, Env, Os, Outcome, Payload};

/// What the user pressed, reduced to what the installer cares about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Enter,
    /// Esc or `q`: go back, or leave from the menu.
    Back,
    /// Ctrl-C: leave from anywhere.
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Install,
    Uninstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuItem {
    /// `update` is true when myTerm is already installed.
    Install {
        update: bool,
    },
    Uninstall,
    Quit,
}

impl MenuItem {
    pub fn label(self) -> &'static str {
        match self {
            MenuItem::Install { update: false } => "Install myTerm",
            MenuItem::Install { update: true } => "Update myTerm",
            MenuItem::Uninstall => "Uninstall myTerm",
            MenuItem::Quit => "Quit",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    Menu,
    Confirm(Task),
    /// Lines to show, and whether the operation succeeded.
    Result {
        lines: Vec<String>,
        ok: bool,
    },
}

pub struct Model {
    pub env: Env,
    pub payload: Result<Payload, PayloadError>,
    pub screen: Screen,
    pub selected: usize,
    pub quit: bool,
}

impl Model {
    pub fn new(env: Env, payload: Result<Payload, PayloadError>) -> Self {
        Self {
            env,
            payload,
            screen: Screen::Menu,
            selected: 0,
            quit: false,
        }
    }

    /// Number of myTerm files currently on disk at the install location.
    pub fn installed_files(&self) -> usize {
        plan::present_paths(&plan::plan_uninstall(&self.env)).len()
    }

    pub fn items(&self) -> Vec<MenuItem> {
        let installed = self.installed_files() > 0;
        let mut items = Vec::new();
        if self.payload.is_ok() {
            items.push(MenuItem::Install { update: installed });
        }
        if installed {
            items.push(MenuItem::Uninstall);
        }
        items.push(MenuItem::Quit);
        items
    }

    pub fn update(&mut self, key: Key) {
        if key == Key::Quit {
            self.quit = true;
            return;
        }
        match self.screen.clone() {
            Screen::Menu => self.update_menu(key),
            Screen::Confirm(task) => match key {
                Key::Enter => self.screen = self.run_task(task),
                Key::Back => {
                    self.screen = Screen::Menu;
                    self.selected = 0;
                }
                Key::Up | Key::Down => {}
                Key::Quit => unreachable!("handled above"),
            },
            Screen::Result { .. } => {
                if matches!(key, Key::Enter | Key::Back) {
                    self.quit = true;
                }
            }
        }
    }

    fn update_menu(&mut self, key: Key) {
        let items = self.items();
        let count = items.len();
        match key {
            Key::Down => self.selected = (self.selected + 1) % count,
            Key::Up => self.selected = (self.selected + count - 1) % count,
            Key::Back => self.quit = true,
            Key::Enter => match items[self.selected.min(count - 1)] {
                MenuItem::Install { .. } => self.screen = Screen::Confirm(Task::Install),
                MenuItem::Uninstall => self.screen = Screen::Confirm(Task::Uninstall),
                MenuItem::Quit => self.quit = true,
            },
            Key::Quit => unreachable!("handled above"),
        }
    }

    fn run_task(&self, task: Task) -> Screen {
        match task {
            Task::Install => self.run_install(),
            Task::Uninstall => self.run_uninstall(),
        }
    }

    fn run_install(&self) -> Screen {
        let payload = match &self.payload {
            Ok(payload) => payload,
            Err(error) => return failure(error.to_string()),
        };
        let plan = plan::plan_install(&self.env, payload);
        match plan::apply(&plan, false) {
            Ok(outcomes) => {
                let mut lines = vec![format!("myTerm {} installed.", payload.version)];
                lines.extend(
                    outcomes
                        .iter()
                        .map(|o| format!("  {}", cli::describe(o, false))),
                );
                lines.push(String::new());
                lines.push(match self.env.os {
                    Os::Linux => "Find myTerm in your application menu.".to_string(),
                    Os::MacOs => format!("Open {}", plan::install_root(&self.env).display()),
                    Os::Windows => "Find myTerm in the Start menu.".to_string(),
                });
                Screen::Result { lines, ok: true }
            }
            Err(error) => failure(format!(
                "{error}. Files written before the error were left in place."
            )),
        }
    }

    fn run_uninstall(&self) -> Screen {
        let plan = plan::plan_uninstall(&self.env);
        match plan::remove(&plan, false) {
            Ok(outcomes) => {
                let removed: Vec<_> = outcomes
                    .iter()
                    .filter(|o| matches!(o, Outcome::Removed(_)))
                    .collect();
                let mut lines = vec![format!("myTerm removed ({} files).", removed.len())];
                lines.extend(
                    removed
                        .iter()
                        .map(|o| format!("  {}", cli::describe(o, false))),
                );
                lines.push(String::new());
                lines.push("Backups named *.myterm-backup are left in place.".to_string());
                Screen::Result { lines, ok: true }
            }
            Err(error) => failure(error.to_string()),
        }
    }
}

fn failure(message: String) -> Screen {
    Screen::Result {
        lines: vec![format!("Error: {message}")],
        ok: false,
    }
}

/// Map a terminal key event to a [`Key`]. Releases are ignored (Windows
/// reports them); repeats count as presses so a held arrow keeps moving.
pub fn key_from(event: KeyEvent) -> Option<Key> {
    if event.kind == KeyEventKind::Release {
        return None;
    }
    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    match event.code {
        KeyCode::Char('c') if ctrl => Some(Key::Quit),
        _ if ctrl => None,
        KeyCode::Enter => Some(Key::Enter),
        KeyCode::Up | KeyCode::Char('k') => Some(Key::Up),
        KeyCode::Down | KeyCode::Char('j') => Some(Key::Down),
        KeyCode::Esc | KeyCode::Char('q') => Some(Key::Back),
        _ => None,
    }
}

const ACCENT: Color = Color::Rgb(0xff, 0x3d, 0x9a);
const CYAN: Color = Color::Rgb(0x22, 0xd3, 0xee);

fn os_label(os: Os) -> &'static str {
    match os {
        Os::Linux => "Linux",
        Os::MacOs => "macOS",
        Os::Windows => "Windows",
    }
}

pub fn draw(frame: &mut Frame, model: &Model) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    let version = model
        .payload
        .as_ref()
        .map(|p| p.version.clone())
        .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string());
    let title = Line::from(vec![
        Span::styled(">_ ", Style::new().fg(CYAN).bold()),
        Span::styled("myTerm installer", Style::new().fg(ACCENT).bold()),
        Span::styled(format!("  v{version}"), Style::new().dim()),
    ]);
    frame.render_widget(
        Paragraph::new(title).block(Block::bordered().border_style(Style::new().fg(ACCENT))),
        header,
    );

    let (lines, hint) = match &model.screen {
        Screen::Menu => (menu_lines(model), "Up/Down move  Enter select  q quit"),
        Screen::Confirm(task) => (
            confirm_lines(model, *task, body.height as usize),
            "Enter confirm  Esc back",
        ),
        Screen::Result { lines, ok } => (
            result_lines(lines, *ok, body.height as usize),
            "Enter close",
        ),
    };
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(Block::new().padding(Padding::horizontal(1))),
        body,
    );
    frame.render_widget(
        Paragraph::new(Span::styled(hint, Style::new().fg(CYAN))).alignment(Alignment::Center),
        footer,
    );
}

fn menu_lines(model: &Model) -> Vec<Line<'static>> {
    let installed = model.installed_files();
    let status = if installed > 0 {
        format!("already installed ({installed} files)")
    } else {
        "not installed".to_string()
    };
    let mut lines = vec![
        Line::from(format!("System:   {}", os_label(model.env.os))),
        Line::from(format!(
            "Location: {}",
            plan::install_root(&model.env).display()
        )),
        Line::from(format!("Status:   {status}")),
    ];
    if let Err(error) = &model.payload {
        let red = Style::new().fg(Color::Red);
        lines.push(Line::from(""));
        match error {
            // The command goes on its own line so wrapping never splits it.
            PayloadError::MissingBinary => {
                lines.push(Line::styled(
                    "Cannot install: this installer was built without the myTerm binary.",
                    red,
                ));
                lines.push(Line::from("Build it first with:"));
                lines.push(Line::styled(
                    "    cargo build --release -p myterm",
                    Style::new().fg(CYAN),
                ));
                lines.push(Line::from(
                    "then rebuild the installer (or set MYTERM_BIN to the binary's path).",
                ));
            }
            other => lines.push(Line::styled(format!("Cannot install: {other}"), red)),
        }
    }
    lines.push(Line::from(""));
    let items = model.items();
    let selected = model.selected.min(items.len() - 1);
    for (index, item) in items.iter().enumerate() {
        if index == selected {
            lines.push(Line::styled(
                format!("> {}", item.label()),
                Style::new().fg(ACCENT).bold(),
            ));
        } else {
            lines.push(Line::from(format!("  {}", item.label())));
        }
    }
    lines
}

/// Show as many paths as fit, then how many were left out.
fn limited(paths: Vec<String>, room: usize) -> Vec<Line<'static>> {
    let room = room.max(1);
    let mut lines: Vec<Line<'static>> = Vec::new();
    if paths.len() <= room {
        lines.extend(paths.into_iter().map(|p| Line::from(format!("  {p}"))));
    } else {
        let shown = room.saturating_sub(1);
        let hidden = paths.len() - shown;
        lines.extend(
            paths
                .into_iter()
                .take(shown)
                .map(|p| Line::from(format!("  {p}"))),
        );
        lines.push(Line::styled(
            format!("  ... and {hidden} more"),
            Style::new().dim(),
        ));
    }
    lines
}

fn confirm_lines(model: &Model, task: Task, height: usize) -> Vec<Line<'static>> {
    let (heading, paths, note) = match task {
        Task::Install => {
            let plan = match &model.payload {
                Ok(payload) => plan::plan_install(&model.env, payload),
                Err(_) => plan::plan_uninstall(&model.env),
            };
            (
                "This will install these files:",
                plan.files
                    .iter()
                    .map(|f| f.path.display().to_string())
                    .collect(),
                "A file that already exists with other contents is kept as *.myterm-backup.",
            )
        }
        Task::Uninstall => (
            "This will remove these files:",
            plan::present_paths(&plan::plan_uninstall(&model.env))
                .iter()
                .map(|p| p.display().to_string())
                .collect(),
            "Backups named *.myterm-backup are left in place.",
        ),
    };
    let mut lines = vec![Line::styled(heading, Style::new().bold()), Line::from("")];
    // Two lines are taken by the heading, two by the closing note.
    lines.extend(limited(paths, height.saturating_sub(4)));
    lines.push(Line::from(""));
    lines.push(Line::styled(note, Style::new().dim()));
    lines
}

fn result_lines(lines: &[String], ok: bool, height: usize) -> Vec<Line<'static>> {
    let color = if ok { Color::Green } else { Color::Red };
    let mut out = Vec::new();
    for (index, text) in lines.iter().take(height.max(1)).enumerate() {
        out.push(if index == 0 {
            Line::styled(text.clone(), Style::new().fg(color).bold())
        } else {
            Line::from(text.clone())
        });
    }
    out
}

/// Run the interactive installer until the user leaves it.
pub fn run(env: Env, payload: Result<Payload, PayloadError>) -> std::io::Result<()> {
    let mut terminal = ratatui::init();
    let mut model = Model::new(env, payload);
    let result = event_loop(&mut terminal, &mut model);
    ratatui::restore();
    result
}

fn event_loop(terminal: &mut ratatui::DefaultTerminal, model: &mut Model) -> std::io::Result<()> {
    while !model.quit {
        terminal.draw(|frame| draw(frame, model))?;
        if let Event::Key(event) = event::read()? {
            if let Some(key) = key_from(event) {
                model.update(key);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{Os, PNG_SIZES_FOR_TESTS};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    fn home() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "myterm-installer-tui-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn env_in(home: &Path) -> Env {
        Env {
            os: Os::Linux,
            home: home.to_path_buf(),
            local_app_data: None,
            app_data: None,
            prefix: None,
        }
    }

    fn payload() -> Payload {
        Payload {
            version: "1.2.3".into(),
            binary: b"BIN".to_vec(),
            desktop: "[Desktop Entry]\n".into(),
            svg: b"<svg/>".to_vec(),
            png: PNG_SIZES_FOR_TESTS.iter().map(|s| (*s, vec![1])).collect(),
            icns: vec![1],
            ico: vec![1],
        }
    }

    fn model(home: &Path) -> Model {
        Model::new(env_in(home), Ok(payload()))
    }

    fn press(model: &mut Model, keys: &[Key]) {
        for key in keys {
            model.update(*key);
        }
    }

    fn screen_text(model: &Model) -> String {
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| draw(frame, model)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        let width = buffer.area.width as usize;
        buffer
            .content()
            .chunks(width)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    // ---- keys ----

    fn event(code: KeyCode, modifiers: KeyModifiers, kind: KeyEventKind) -> KeyEvent {
        let mut e = KeyEvent::new(code, modifiers);
        e.kind = kind;
        e
    }

    #[test]
    fn keys_are_mapped_and_releases_are_ignored() {
        let press = |code| event(code, KeyModifiers::NONE, KeyEventKind::Press);
        assert_eq!(key_from(press(KeyCode::Enter)), Some(Key::Enter));
        assert_eq!(key_from(press(KeyCode::Up)), Some(Key::Up));
        assert_eq!(key_from(press(KeyCode::Char('k'))), Some(Key::Up));
        assert_eq!(key_from(press(KeyCode::Down)), Some(Key::Down));
        assert_eq!(key_from(press(KeyCode::Char('j'))), Some(Key::Down));
        assert_eq!(key_from(press(KeyCode::Esc)), Some(Key::Back));
        assert_eq!(key_from(press(KeyCode::Char('q'))), Some(Key::Back));
        assert_eq!(key_from(press(KeyCode::Char('x'))), None);
        assert_eq!(
            key_from(event(
                KeyCode::Char('c'),
                KeyModifiers::CONTROL,
                KeyEventKind::Press
            )),
            Some(Key::Quit)
        );
        assert_eq!(
            key_from(event(
                KeyCode::Enter,
                KeyModifiers::NONE,
                KeyEventKind::Release
            )),
            None,
            "Windows reports key releases too"
        );
    }

    // ---- menu ----

    #[test]
    fn a_fresh_machine_offers_install_and_quit() {
        let h = home();
        let m = model(&h);
        assert_eq!(m.installed_files(), 0);
        assert_eq!(
            m.items(),
            vec![MenuItem::Install { update: false }, MenuItem::Quit]
        );
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn an_installed_machine_offers_update_uninstall_and_quit() {
        let h = home();
        crate::plan::apply(&crate::plan::plan_install(&env_in(&h), &payload()), false).unwrap();
        let m = model(&h);
        assert_eq!(m.installed_files(), 3 + PNG_SIZES_FOR_TESTS.len());
        assert_eq!(
            m.items(),
            vec![
                MenuItem::Install { update: true },
                MenuItem::Uninstall,
                MenuItem::Quit
            ]
        );
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn without_a_payload_install_is_not_offered() {
        let h = home();
        let m = Model::new(env_in(&h), Err(PayloadError::MissingBinary));
        assert_eq!(m.items(), vec![MenuItem::Quit]);
        let text = screen_text(&m).replace('\\', "/");
        assert!(text.contains("cargo build --release -p myterm"), "{text}");
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn selection_moves_with_wraparound() {
        let h = home();
        let mut m = model(&h);
        press(&mut m, &[Key::Down]);
        assert_eq!(m.selected, 1);
        press(&mut m, &[Key::Down]);
        assert_eq!(m.selected, 0, "wraps to the top");
        press(&mut m, &[Key::Up]);
        assert_eq!(m.selected, 1, "wraps to the bottom");
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn back_leaves_from_the_menu_and_ctrl_c_from_anywhere() {
        let h = home();
        let mut m = model(&h);
        press(&mut m, &[Key::Back]);
        assert!(m.quit);

        let mut m = model(&h);
        press(&mut m, &[Key::Enter, Key::Quit]);
        assert!(m.quit, "even on the confirm screen");

        let mut m = model(&h);
        press(&mut m, &[Key::Down, Key::Enter]);
        assert!(m.quit, "Quit item");
        std::fs::remove_dir_all(&h).unwrap();
    }

    // ---- install / uninstall flow ----

    #[test]
    fn confirm_screen_can_be_cancelled_without_touching_the_disk() {
        let h = home();
        let mut m = model(&h);
        press(&mut m, &[Key::Enter]);
        assert_eq!(m.screen, Screen::Confirm(Task::Install));
        press(&mut m, &[Key::Back]);
        assert_eq!(m.screen, Screen::Menu);
        assert!(!h.join(".local").exists());
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn confirming_installs_and_shows_the_result() {
        let h = home();
        let mut m = model(&h);
        press(&mut m, &[Key::Enter, Key::Enter]);
        match &m.screen {
            Screen::Result { ok, lines } => {
                assert!(*ok, "{lines:?}");
                assert!(lines.iter().any(|l| l.contains("installed")), "{lines:?}");
            }
            other => panic!("expected a result, got {other:?}"),
        }
        assert_eq!(std::fs::read(h.join(".local/bin/myterm")).unwrap(), b"BIN");
        press(&mut m, &[Key::Enter]);
        assert!(m.quit, "Enter closes the result screen");
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn uninstalling_removes_the_files() {
        let h = home();
        crate::plan::apply(&crate::plan::plan_install(&env_in(&h), &payload()), false).unwrap();
        let mut m = model(&h);
        // Items: Update, Uninstall, Quit.
        press(&mut m, &[Key::Down, Key::Enter]);
        assert_eq!(m.screen, Screen::Confirm(Task::Uninstall));
        press(&mut m, &[Key::Enter]);
        match &m.screen {
            Screen::Result { ok, lines } => {
                assert!(*ok, "{lines:?}");
                assert!(lines.iter().any(|l| l.contains("removed")), "{lines:?}");
            }
            other => panic!("expected a result, got {other:?}"),
        }
        assert!(!h.join(".local/bin/myterm").exists());
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn a_failed_install_is_reported_not_hidden() {
        let h = home();
        // `.local` is a file, so the directories cannot be created.
        std::fs::write(h.join(".local"), b"in the way").unwrap();
        let mut m = model(&h);
        press(&mut m, &[Key::Enter, Key::Enter]);
        match &m.screen {
            Screen::Result { ok, lines } => {
                assert!(!*ok);
                assert!(
                    lines.iter().any(|l| l.to_lowercase().contains("error")),
                    "{lines:?}"
                );
            }
            other => panic!("expected a result, got {other:?}"),
        }
        std::fs::remove_dir_all(&h).unwrap();
    }

    // ---- drawing ----

    #[test]
    fn the_menu_shows_the_system_the_location_and_the_status() {
        let m = Model::new(env_in(Path::new("/h")), Ok(payload()));
        let text = screen_text(&m).replace('\\', "/");
        assert!(text.contains("myTerm installer"), "{text}");
        assert!(text.contains("Linux"), "{text}");
        assert!(text.contains("/h/.local"), "{text}");
        assert!(text.contains("not installed"), "{text}");
        assert!(text.contains("Install myTerm"), "{text}");
        assert!(text.contains("Quit"), "{text}");
    }

    #[test]
    fn the_menu_says_when_myterm_is_already_installed() {
        let h = home();
        crate::plan::apply(&crate::plan::plan_install(&env_in(&h), &payload()), false).unwrap();
        let text = screen_text(&model(&h));
        assert!(text.contains("already installed"), "{text}");
        assert!(
            text.contains("Update myTerm") && text.contains("Uninstall myTerm"),
            "{text}"
        );
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn the_confirm_screen_lists_the_files_it_will_write() {
        let mut m = Model::new(env_in(Path::new("/h")), Ok(payload()));
        press(&mut m, &[Key::Enter]);
        let text = screen_text(&m).replace('\\', "/");
        assert!(text.contains("/h/.local/bin/myterm"), "{text}");
        assert!(text.contains("Enter"), "key hint: {text}");
    }

    #[test]
    fn a_long_file_list_is_truncated_with_a_count() {
        let mut m = Model::new(env_in(Path::new("/h")), Ok(payload()));
        press(&mut m, &[Key::Enter]);
        let mut terminal = Terminal::new(TestBackend::new(100, 12)).unwrap();
        terminal.draw(|frame| draw(frame, &m)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("more"), "{text}");
    }

    #[test]
    fn the_selected_item_is_marked() {
        let m = Model::new(env_in(Path::new("/h")), Ok(payload()));
        let text = screen_text(&m).replace('\\', "/");
        let line = text.lines().find(|l| l.contains("Install myTerm")).unwrap();
        assert!(line.contains('>'), "marker missing: {line:?}");
        let quit = text.lines().find(|l| l.contains("Quit")).unwrap();
        assert!(
            !quit.contains('>'),
            "only the selected item is marked: {quit:?}"
        );
    }
}
