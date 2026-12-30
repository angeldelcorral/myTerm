//! myTerm: a fast, native, cross-platform terminal emulator.

// A console-subsystem exe makes Windows open an extra console window whenever
// it is launched from Explorer or a launcher. `attach_parent_console` restores
// `--help`, `--version` and error output when started from a terminal.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod blink;
mod canvas;
mod chrome;
mod clipboard;
mod icon;
mod keys;
mod mouse;
mod pointer;
mod quads;
mod renderer;
mod settings_window;
mod shortcuts;
mod terminal;
mod updater;

use std::collections::HashMap;
use std::sync::Arc;

use clipboard::Clipboard;
use myterm_core::keymap::{Command, KeyBinding, Keymap};
use myterm_core::layout::{Axis, PaneId, Rect};
use myterm_core::settings::{Change, SettingsAction, SettingsScreen, Themes};
use myterm_core::tabs::{Closed, Tabs};
use myterm_core::update::{UpdateAction, UpdatePrompt, UpdateScreen};
use myterm_core::{command_line, Config, Grid, SetupAction, SetupMenu, ShellPicker};
use renderer::{grid_size, Focus, PaneView, Renderer, ScrollBar, Theme};
use settings_window::{Outcome, SettingsWindow};
use shortcuts::Action;
use terminal::{Terminal, UserEvent};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

/// Cells a pane grows or shrinks per resize shortcut.
const RESIZE_COLS: u16 = 2;
const RESIZE_ROWS: u16 = 1;

/// What one pane looks like this frame: where it is, its screen, its cursor and
/// whether it has the keyboard.
type Snapshot = (Rect, Grid, Option<(usize, usize)>, bool, Option<ScrollBar>);

/// Longest folder shown in a tab that is not the active one.
const SHORT_LABEL: usize = chrome::MAX_LABEL;
/// How long the active tab's folder rests before it starts to scroll.
const MARQUEE_PAUSE_MS: usize = 1500;
/// How often the scrolling folder moves one character.
const MARQUEE_STEP_MS: usize = 180;
/// Redraw this long after the last output, for labels that read the process table.
const SETTLE_MS: u64 = 600;

/// Application state driven by winit's `ApplicationHandler`.
struct App {
    config: Config,
    theme: Theme,
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    /// The tabs and the panes inside them. Pane ids are also the keys of
    /// `sessions`.
    tabs: Tabs,
    /// One running session per pane.
    sessions: HashMap<PaneId, Terminal>,
    /// Shell menu overlay; while open it receives all keyboard input.
    picker: Option<ShellPicker>,
    /// Install menu for oh-my-zsh / oh-my-posh; mutually exclusive with `picker`.
    setup: Option<SetupMenu>,
    /// The settings window, an OS window of its own beside the terminal.
    settings: Option<SettingsWindow>,
    /// First-run welcome screen; it takes all keyboard input while shown.
    welcome: bool,
    /// Help screen (settings location and shortcuts); takes all keyboard input.
    help: bool,
    /// The update notice; it takes all keyboard input while shown.
    update: Option<UpdatePrompt>,
    /// The release the notice is about, kept to download it.
    update_found: Option<myterm_update::Available>,
    /// A release found in the background while another screen was open.
    update_waiting: Option<myterm_update::Available>,
    /// The folder shown scrolling in the active tab and when it started.
    marquee: std::cell::RefCell<(usize, String, std::time::Instant)>,
    /// Whether a tab label scrolled in the last frame, so a timer must redraw.
    scrolling: std::cell::Cell<bool>,
    /// When to redraw once more after the last output, so a label that looks
    /// at the process table catches up.
    settle: Option<std::time::Instant>,
    /// When the scroll bars hide again: a redraw is due then.
    bar_until: Option<std::time::Instant>,
    /// Where the installer put this copy; `None` when it did not.
    update_prefix: Option<std::path::PathBuf>,
    /// The installer running after us. Its standard input is a pipe we hold
    /// open; it closes when this process ends, which tells the installer that
    /// myTerm has exited.
    handoff: Option<std::process::Child>,
    /// Id given to the next spawned session. It differs from the pane id so a
    /// session replaced by a shell switch can be told apart when it ends.
    next_session_id: u64,
    modifiers: ModifiersState,
    clipboard: Clipboard,
    pointer: mouse::PointerState,
    /// Set when startup failed, so `main` can exit with a non-zero status.
    fatal: bool,
    /// `-e`: what the first tab runs instead of the shell. Taken once.
    first_command: Option<Vec<String>>,
    /// `--working-directory`: where the first tab starts.
    first_dir: Option<std::path::PathBuf>,
    /// `--app-id`: identifier of the terminal window.
    app_id: Option<String>,
    /// `--title`: title of the terminal window, over the configured one.
    title: Option<String>,
    /// Broadcast mode: `(active tab, tab count)` when it was switched on.
    /// It only holds while both are unchanged, so it never follows the user
    /// into another tab.
    broadcast: Option<(usize, usize)>,
    /// The keyboard shortcuts: the defaults with `[keys]` applied.
    keymap: Keymap,
    /// When a key or output last moved the cursor; a blinking cursor is on
    /// right after it.
    cursor_activity: std::time::Instant,
}

impl App {
    fn new(config: Config, proxy: EventLoopProxy<UserEvent>) -> Self {
        let theme = Theme::from_config(&config.theme);
        let (tabs, _first_pane) = Tabs::new();
        let (keymap, problems) = Keymap::new(cfg!(target_os = "macos"), &config.keys);
        for problem in problems {
            eprintln!("myterm: {problem}");
        }
        Self {
            config,
            theme,
            proxy,
            window: None,
            renderer: None,
            tabs,
            sessions: HashMap::new(),
            picker: None,
            setup: None,
            settings: None,
            welcome: false,
            help: false,
            update: None,
            update_found: None,
            update_waiting: None,
            marquee: std::cell::RefCell::new((
                usize::MAX,
                String::new(),
                std::time::Instant::now(),
            )),
            scrolling: std::cell::Cell::new(false),
            settle: None,
            bar_until: None,
            update_prefix: updater::install_prefix(),
            handoff: None,
            next_session_id: 0,
            modifiers: ModifiersState::default(),
            clipboard: Clipboard::default(),
            pointer: mouse::PointerState::default(),
            fatal: false,
            first_command: None,
            first_dir: None,
            app_id: None,
            title: None,
            broadcast: None,
            keymap,
            cursor_activity: std::time::Instant::now(),
        }
    }

    /// Record a startup failure and stop the event loop.
    fn fail(&mut self, event_loop: &ActiveEventLoop, message: &str) {
        eprintln!("myterm: {message}");
        self.fatal = true;
        event_loop.exit();
    }

    fn init(&mut self, event_loop: &ActiveEventLoop) {
        let app_id = self.app_id.as_deref().unwrap_or(icon::APP_ID);
        let title = self.title.as_ref().unwrap_or(&self.config.window.title);
        let attributes = icon::apply(Window::default_attributes(), app_id)
            .with_title(title.clone())
            // Needed to see through it; opaque unless the opacity is lowered.
            .with_transparent(true)
            .with_inner_size(LogicalSize::new(
                self.config.window.width as f64,
                self.config.window.height as f64,
            ))
            .with_min_inner_size(LogicalSize::new(320.0, 200.0));

        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(err) => {
                self.fail(event_loop, &format!("failed to create window: {err}"));
                return;
            }
        };

        let display = event_loop.owned_display_handle();
        let renderer = match Renderer::new(
            Arc::clone(&window),
            display,
            &self.config.font,
            self.config.cursor.shape,
            self.config.window.opacity,
            self.theme,
        ) {
            Ok(renderer) => renderer,
            Err(err) => {
                self.fail(event_loop, &format!("failed to initialize renderer: {err}"));
                return;
            }
        };

        let (cols, rows) = grid_size(
            window.inner_size(),
            renderer.cell_size(),
            renderer.padding(),
        );
        let Some(first_pane) = self.tabs.focused() else {
            return;
        };
        // A launcher that passed a command wants it, not the welcome screen.
        let launched_with_command = self.first_command.is_some();
        let first_config = first_tab_config(&self.config, self.first_command.take());
        let terminal = match Terminal::spawn(
            self.take_session_id(),
            &first_config,
            self.first_dir.as_deref(),
            cols,
            rows,
            self.proxy.clone(),
        ) {
            Ok(terminal) => terminal,
            Err(err) => {
                self.fail(event_loop, &err);
                return;
            }
        };
        self.sessions.insert(first_pane, terminal);

        // Dead keys (~, ", accents) and compose sequences come from the system's
        // input method as committed text, as in every other application.
        window.set_ime_allowed(true);
        self.window = Some(window);
        self.renderer = Some(renderer);
        self.welcome = !launched_with_command && Config::is_first_run(&Config::default_path());
        if updater::background_check_enabled(&self.config, |name| std::env::var(name).ok()) {
            updater::spawn_check(self.proxy.clone(), false);
        }
        // The first session was sized for the whole window: fit it to its pane.
        self.relayout();
    }

    /// Show a release found while another screen was open, once none is.
    fn show_waiting_update(&mut self) {
        if self.welcome
            || self.help
            || self.picker.is_some()
            || self.setup.is_some()
            || self.update.is_some()
        {
            return;
        }
        if let Some(found) = self.update_waiting.take() {
            self.show_update(found);
        }
    }

    fn show_update(&mut self, found: myterm_update::Available) {
        let offer = updater::offer_for(&found, self.sessions.len(), &self.update_prefix);
        self.update = Some(UpdatePrompt::offer(offer));
        self.update_found = Some(found);
        self.request_redraw();
    }

    fn close_update(&mut self) {
        self.update = None;
        self.update_found = None;
        self.request_redraw();
    }

    fn on_update_key(&mut self, event: &KeyEvent) {
        let Some(key) = updater::update_key(&event.logical_key) else {
            return;
        };
        // A failed check has no release to install: Enter tries the check again.
        let check_failed = self.update_found.is_none()
            && self
                .update
                .as_ref()
                .is_some_and(|p| matches!(p.screen(), UpdateScreen::Failed(_)));
        if check_failed && key == myterm_core::update::UpdateKey::Enter {
            self.close_update();
            updater::spawn_check(self.proxy.clone(), true);
            return;
        }
        let Some(prompt) = self.update.as_mut() else {
            return;
        };
        match prompt.press(key) {
            UpdateAction::None => self.request_redraw(),
            UpdateAction::Close => self.close_update(),
            UpdateAction::Skip(version) => {
                updater::remember_skip(version);
                self.close_update();
            }
            UpdateAction::Install => {
                if let Some(found) = self.update_found.clone() {
                    updater::spawn_download(self.proxy.clone(), found);
                }
                self.request_redraw();
            }
        }
    }

    /// The installer is downloaded and verified: start it, then close myTerm
    /// so it can replace the files.
    fn hand_over(&mut self, event_loop: &ActiveEventLoop, installer: std::path::PathBuf) {
        let downloading = self
            .update
            .as_ref()
            .is_some_and(|p| *p.screen() == UpdateScreen::Downloading);
        let (true, Some(prefix)) = (downloading, self.update_prefix.clone()) else {
            return;
        };
        match myterm_update::install::spawn_handoff(&installer, &prefix, &updater::log_path()) {
            Ok(child) => {
                self.handoff = Some(child);
                for terminal in self.sessions.values_mut() {
                    terminal.shutdown();
                }
                event_loop.exit();
            }
            Err(error) => self.update_failed(error.to_string()),
        }
    }

    /// A download or hand-over failed. Only the screen that is waiting for it
    /// changes; a late result for a screen that is gone is ignored.
    fn update_failed(&mut self, message: String) {
        if let Some(prompt) = self.update.as_mut() {
            if *prompt.screen() == UpdateScreen::Downloading {
                prompt.failed(message);
                self.request_redraw();
            }
        }
    }

    fn take_session_id(&mut self) -> u64 {
        let id = self.next_session_id;
        self.next_session_id += 1;
        id
    }

    /// Close the welcome screen and record that it was seen.
    fn dismiss_welcome(&mut self) {
        self.welcome = false;
        let path = Config::default_path();
        if let Err(err) = Config::mark_onboarded(&path) {
            eprintln!("myterm: could not create {}: {err}", path.display());
        }
    }

    /// Handle a key on the welcome screen. Every key is consumed.
    fn on_welcome_key(&mut self, event: &KeyEvent) {
        if is_character(&event.logical_key, 'd')
            && default_terminal_supported()
            && !default_terminal_is_set()
        {
            self.dismiss_welcome();
            if let Err(err) = set_default_terminal(true) {
                eprintln!("myterm: could not make myTerm the default terminal: {err}");
            }
        } else if is_character(&event.logical_key, 's') {
            self.dismiss_welcome();
            self.toggle_picker();
        } else if is_character(&event.logical_key, 'i') {
            self.dismiss_welcome();
            self.toggle_setup();
        } else if matches!(
            event.logical_key,
            Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Escape)
        ) {
            self.dismiss_welcome();
        }
        self.request_redraw();
    }

    /// Open the help screen, or close it when already open.
    fn toggle_help(&mut self) {
        self.picker = None;
        self.setup = None;
        self.help = !self.help;
        self.request_redraw();
    }

    /// Handle a key on the help screen. Every key is consumed.
    fn on_help_key(&mut self, event: &KeyEvent) {
        if matches!(
            event.logical_key,
            Key::Named(NamedKey::Enter | NamedKey::Escape | NamedKey::F1)
        ) {
            self.help = false;
        }
        self.request_redraw();
    }

    /// Open the settings window, or bring it forward when already open.
    fn open_settings(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.settings {
            window.focus();
            return;
        }
        let themes = Themes {
            zsh: myterm_core::themes::zsh_dir()
                .map(|dir| myterm_core::themes::zsh_themes(&dir))
                .unwrap_or_default(),
            bash: myterm_core::themes::bash_dir()
                .map(|dir| myterm_core::themes::bash_themes(&dir))
                .unwrap_or_default(),
            posh: myterm_core::themes::posh_dir()
                .map(|dir| myterm_core::themes::posh_themes(&dir))
                .unwrap_or_default(),
        };
        let fonts = self
            .renderer
            .as_ref()
            .map(Renderer::monospace_families)
            .unwrap_or_default();
        let mut screen = SettingsScreen::new(
            &self.config,
            &Config::available_shells(),
            &fonts,
            &themes,
            &updater::current_version().to_string(),
            &Config::default_path().display().to_string(),
        );
        if self
            .renderer
            .as_ref()
            .is_some_and(|r| !r.supports_opacity())
        {
            screen = screen.without_opacity();
        }
        if default_terminal_supported() {
            screen = screen.with_default_terminal(default_terminal_is_set());
        }
        match SettingsWindow::open(event_loop, event_loop.owned_display_handle(), screen) {
            Ok(window) => self.settings = Some(window),
            Err(err) => eprintln!("myterm: {err}"),
        }
    }

    /// Carry out what the settings window asked for.
    fn run_settings_action(&mut self, action: SettingsAction) {
        match action {
            SettingsAction::None => {}
            SettingsAction::Close => self.settings = None,
            SettingsAction::CheckUpdates => updater::spawn_check(self.proxy.clone(), true),
            SettingsAction::Save(change) => {
                let notice = self.apply_change(&change);
                if let Some(window) = self.settings.as_mut() {
                    window.set_notice(&notice);
                }
            }
        }
    }

    /// Rebuild the shortcut table after `[keys]` changed.
    fn rebuild_keymap(&mut self) {
        self.keymap = Keymap::new(cfg!(target_os = "macos"), &self.config.keys).0;
    }

    /// Write one setting to the config file and to the running config. Returns
    /// the line to show under the list.
    fn apply_change(&mut self, change: &Change) -> String {
        use myterm_core::config::toml_string;
        let (table, key, raw, mut note) = match change {
            Change::Shell(shell) => (None, "shell", toml_string(shell), "applies to new tabs"),
            Change::FontFamily(name) => (
                Some("font"),
                "family",
                toml_string(name),
                "applies after a restart",
            ),
            Change::FontSize(size) => (
                Some("font"),
                "size",
                size.to_string(),
                "applies after a restart",
            ),
            Change::FontBold(on) => (
                Some("font"),
                "bold",
                on.to_string(),
                "applies after a restart",
            ),
            Change::ZshTheme(name) => (
                Some("shell_integration"),
                "zsh_theme",
                toml_string(name),
                "applies to new tabs",
            ),
            Change::BashTheme(name) => (
                Some("shell_integration"),
                "oh_my_bash_theme",
                toml_string(name),
                "applies to new tabs",
            ),
            Change::PoshTheme(name) => (
                Some("shell_integration"),
                "oh_my_posh_theme",
                toml_string(name),
                "applies to new tabs",
            ),
            Change::Colors(colors) => {
                let path = Config::default_path();
                for (key, value) in colors {
                    if let Err(err) = Config::save_value(
                        &path,
                        Some("theme"),
                        key.toml_key(),
                        &toml_string(value),
                    ) {
                        return format!("Could not save to {}: {err}", path.display());
                    }
                    self.config.theme.set(*key, value.clone());
                }
                self.theme = Theme::from_config(&self.config.theme);
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_theme(self.theme);
                }
                self.request_redraw();
                return "Saved; the terminal uses the new colors now.".to_string();
            }
            Change::Shortcut { command, chord } => (
                Some("keys"),
                command.name(),
                toml_string(chord.as_deref().unwrap_or("none")),
                "the shortcut works now",
            ),
            Change::ResetShortcuts => {
                let path = Config::default_path();
                for command in Command::ALL {
                    if let Err(err) = Config::remove_value(&path, Some("keys"), command.name()) {
                        return format!("Could not save to {}: {err}", path.display());
                    }
                }
                // A `[keys]` written in a form that cannot be edited line by
                // line stays; say so instead of claiming it is reset.
                if Config::load(&path).is_ok_and(|saved| !saved.keys.is_empty()) {
                    return format!(
                        "Some shortcuts are written in a form myTerm cannot remove; edit {} by hand.",
                        path.display()
                    );
                }
                self.config.keys.clear();
                self.rebuild_keymap();
                return "Saved; every shortcut is back to its default.".to_string();
            }
            Change::CursorShape(shape) => (
                Some("cursor"),
                "shape",
                toml_string(shape.name()),
                "the cursor changed now",
            ),
            Change::CursorBlink(on) => (Some("cursor"), "blink", on.to_string(), "applies now"),
            Change::LineHeight(percent) => (
                Some("font"),
                "line_height",
                (*percent as f32 / 100.0).to_string(),
                "applies now",
            ),
            Change::Ligatures(on) => (Some("font"), "ligatures", on.to_string(), "applies now"),
            Change::Opacity(percent) => (
                Some("window"),
                "opacity",
                (*percent as f32 / 100.0).to_string(),
                "applies now",
            ),
            Change::Scrollback(lines) => {
                (None, "scrollback", lines.to_string(), "applies to new tabs")
            }
            Change::WindowWidth(px) => (
                Some("window"),
                "width",
                px.to_string(),
                "applies at the next start",
            ),
            Change::WindowHeight(px) => (
                Some("window"),
                "height",
                px.to_string(),
                "applies at the next start",
            ),
            Change::WindowTitle(title) => (
                Some("window"),
                "title",
                toml_string(title),
                "the title changed now",
            ),
            Change::DefaultTerminal(on) => {
                return match set_default_terminal(*on) {
                    Ok(()) if *on => "Saved; myTerm is now the default terminal.".to_string(),
                    Ok(()) => "Saved; myTerm is no longer the default terminal.".to_string(),
                    Err(err) => format!("Could not change the default terminal: {err}"),
                };
            }
            Change::UpdateCheck(on) => (
                Some("update"),
                "check",
                on.to_string(),
                "applies at the next start",
            ),
        };
        let path = Config::default_path();
        if let Err(err) = Config::save_value(&path, table, key, &raw) {
            return format!("Could not save to {}: {err}", path.display());
        }
        let theme = |name: &String| Some(name.clone()).filter(|n| !n.is_empty());
        match change {
            Change::Shell(shell) => self.config.shell = Some(shell.clone()),
            Change::FontFamily(name) => self.config.font.family = name.clone(),
            Change::FontSize(size) => self.config.font.size = *size,
            Change::FontBold(on) => self.config.font.bold = *on,
            Change::ZshTheme(name) => self.config.shell_integration.zsh_theme = theme(name),
            Change::BashTheme(name) => self.config.shell_integration.oh_my_bash_theme = theme(name),
            Change::PoshTheme(name) => self.config.shell_integration.oh_my_posh_theme = theme(name),
            Change::UpdateCheck(on) => self.config.update.check = *on,
            Change::Scrollback(lines) => self.config.scrollback = *lines as usize,
            Change::CursorShape(shape) => {
                self.config.cursor.shape = *shape;
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_cursor_shape(*shape);
                }
                self.request_redraw();
            }
            Change::CursorBlink(on) => {
                self.config.cursor.blink = *on;
                self.cursor_activity = std::time::Instant::now();
                self.request_redraw();
            }
            Change::LineHeight(percent) => {
                self.config.font.line_height = *percent as f32 / 100.0;
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_line_height(self.config.font.line_height);
                }
                self.relayout();
            }
            Change::Ligatures(on) => {
                self.config.font.ligatures = *on;
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_ligatures(*on);
                }
                self.request_redraw();
            }
            Change::Opacity(percent) => {
                self.config.window.opacity = *percent as f32 / 100.0;
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_opacity(self.config.window.opacity);
                    if !renderer.supports_opacity() {
                        note = "this system cannot draw a see-through window";
                    }
                }
                self.request_redraw();
            }
            Change::WindowWidth(px) => self.config.window.width = *px,
            Change::WindowHeight(px) => self.config.window.height = *px,
            Change::WindowTitle(title) => {
                self.config.window.title = title.clone();
                if let Some(window) = &self.window {
                    window.set_title(title);
                }
            }
            Change::Shortcut { command, chord } => {
                let written = chord.clone().unwrap_or_else(|| "none".to_string());
                self.config
                    .keys
                    .insert(command.name().to_string(), KeyBinding::One(written));
                self.rebuild_keymap();
            }
            Change::DefaultTerminal(_) | Change::Colors(_) | Change::ResetShortcuts => {}
        }
        format!("Saved; {note}.")
    }

    /// Open the install menu, or close it when already open.
    fn toggle_setup(&mut self) {
        self.picker = None;
        self.help = false;
        if self.setup.take().is_none() {
            self.setup = Some(SetupMenu::detect(&self.config.resolved_shell()));
        }
        self.request_redraw();
    }

    /// Handle a key while the install menu is open. Every key is consumed.
    fn on_setup_key(&mut self, event: &KeyEvent) {
        let Some(menu) = &mut self.setup else {
            return;
        };
        let action = match &event.logical_key {
            Key::Named(NamedKey::ArrowUp) => {
                menu.select_previous();
                SetupAction::None
            }
            Key::Named(NamedKey::ArrowDown) => {
                menu.select_next();
                SetupAction::None
            }
            Key::Named(NamedKey::Enter) => menu.enter(),
            Key::Named(NamedKey::Escape) => menu.back(),
            _ => SetupAction::None,
        };
        match action {
            SetupAction::None => {}
            SetupAction::Close => self.setup = None,
            SetupAction::Run(commands) => {
                self.setup = None;
                // The commands are typed into the user's own shell, so they and
                // their output stay visible and Ctrl+C interrupts them.
                let line = command_line(&commands, &self.config.resolved_shell());
                if let Some(terminal) = self.focused_terminal() {
                    terminal.write(line.as_bytes());
                    terminal.write(b"\r");
                }
            }
        }
        self.request_redraw();
    }

    /// Open the shell menu, or close it when already open.
    fn toggle_picker(&mut self) {
        self.setup = None;
        self.help = false;
        if self.picker.take().is_none() {
            let current = self.config.resolved_shell();
            self.picker = Some(ShellPicker::new(Config::available_shells(), &current));
        }
        self.request_redraw();
    }

    /// Handle a key while the menu is open. Every key is consumed.
    fn on_picker_key(&mut self, event: &KeyEvent) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        match &event.logical_key {
            Key::Named(NamedKey::ArrowUp) => picker.select_previous(),
            Key::Named(NamedKey::ArrowDown) => picker.select_next(),
            Key::Named(NamedKey::Escape) => self.picker = None,
            Key::Named(NamedKey::Enter) => {
                let shell = picker.selected().to_string();
                let changed = picker.changed();
                self.picker = None;
                // Choosing the running shell just closes the menu.
                if changed && self.switch_shell(&shell) {
                    self.remember_shell(&shell);
                }
            }
            _ => {}
        }
        self.request_redraw();
    }

    /// Persist the chosen shell so the next launch starts with it.
    fn remember_shell(&self, shell: &str) {
        let path = Config::default_path();
        if let Err(err) = Config::save_shell(&path, shell) {
            eprintln!("myterm: could not save shell to {}: {err}", path.display());
        }
    }

    /// Replace the focused pane's session with a new one using `shell`.
    ///
    /// The new session starts first so a failure keeps the current one.
    /// Returns whether the switch happened.
    fn switch_shell(&mut self, shell: &str) -> bool {
        let Some(pane) = self.tabs.focused() else {
            return false;
        };
        let Some(rect) = self.rect_of(pane) else {
            return false;
        };
        let mut config = self.config.clone();
        config.shell = Some(shell.to_string());
        match self.spawn_in(&config, rect) {
            Ok(terminal) => {
                if let Some(mut old) = self.sessions.insert(pane, terminal) {
                    old.shutdown();
                }
                self.config = config;
                true
            }
            Err(err) => {
                eprintln!("myterm: could not switch to {shell}: {err}");
                false
            }
        }
    }

    /// The session of the focused pane.
    fn focused_terminal(&mut self) -> Option<&mut Terminal> {
        let pane = self.tabs.focused()?;
        self.sessions.get_mut(&pane)
    }

    /// Window size in cells.
    fn cells(&self) -> Option<(u16, u16)> {
        let (window, renderer) = (self.window.as_ref()?, self.renderer.as_ref()?);
        Some(grid_size(
            window.inner_size(),
            renderer.cell_size(),
            renderer.padding(),
        ))
    }

    /// The cells the panes share: the window minus the tab bar, which is always
    /// shown.
    fn pane_area(&self) -> Option<Rect> {
        let (cols, rows) = self.cells()?;
        let bar = chrome::BAR_ROWS;
        Some(Rect {
            col: 0,
            row: bar,
            cols,
            rows: rows.saturating_sub(bar).max(1),
        })
    }

    /// The text of each tab in the tab bar: the program running in its
    /// focused pane, or else the folder it is in. The active tab scrolls a
    /// long folder; the others keep its last part.
    fn tab_labels(&self) -> Vec<String> {
        use crate::terminal::TabLabel;
        use myterm_core::tabtitle::{clip, short_path};
        let active = self.tabs.active_index();
        (0..self.tabs.len())
            .map(|index| {
                let label = self
                    .tabs
                    .focused_in(index)
                    .and_then(|pane| self.sessions.get(&pane))
                    .map(|terminal| terminal.tab_label());
                match label {
                    Some(TabLabel::Program(name)) => clip(&name, chrome::MAX_LABEL),
                    Some(TabLabel::Folder(path)) if index == active => self.scrolled(index, &path),
                    Some(TabLabel::Folder(path)) => short_path(&path, SHORT_LABEL),
                    None => String::new(),
                }
            })
            .collect()
    }

    /// The header of every pane of the active tab: what runs in it, and the
    /// close button.
    fn pane_headers(&self, area: Rect) -> Vec<renderer::Run> {
        use crate::terminal::TabLabel;
        let focused = self.tabs.focused();
        let lifted = self.dragged_pane();
        self.tabs
            .active_layout()
            .rects(area)
            .into_iter()
            .map(|(pane, rect)| {
                let label = match self.sessions.get(&pane).map(|t| t.tab_label()) {
                    Some(TabLabel::Program(name)) => name,
                    Some(TabLabel::Folder(path)) => {
                        myterm_core::tabtitle::short_path(&path, chrome::MAX_LABEL * 2)
                    }
                    None => String::new(),
                };
                chrome::pane_header(rect, &label, Some(pane) == focused, Some(pane) == lifted)
            })
            .collect()
    }

    /// `path` as the active tab shows it. When the tab gets the focus, a long
    /// folder scrolls by once, after a pause; then, and for any folder it
    /// changes to later, the tab keeps the last part of it.
    fn scrolled(&self, index: usize, path: &str) -> String {
        use myterm_core::tabtitle::short_path;
        let width = chrome::MAX_LABEL;
        let mut marquee = self.marquee.borrow_mut();
        if marquee.0 != index {
            *marquee = (index, path.to_string(), std::time::Instant::now());
        }
        let len = path.chars().count();
        if marquee.1 != path || len <= width {
            return short_path(path, width);
        }
        let ms = marquee.2.elapsed().as_millis() as usize;
        let tick = ms.saturating_sub(MARQUEE_PAUSE_MS) / MARQUEE_STEP_MS;
        if tick > len - width {
            return short_path(path, width);
        }
        self.scrolling.set(true);
        myterm_core::tabtitle::marquee(path, width, tick)
    }

    fn rect_of(&self, pane: PaneId) -> Option<Rect> {
        let area = self.pane_area()?;
        self.tabs
            .all_rects(area)
            .into_iter()
            .find(|(id, _)| *id == pane)
            .map(|(_, rect)| rect)
    }

    /// Start a session sized for `rect`.
    fn spawn_in(&mut self, config: &Config, rect: Rect) -> Result<Terminal, String> {
        let id = self.take_session_id();
        let (cols, rows) = pointer::inner_size(rect);
        Terminal::spawn(id, config, None, cols, rows, self.proxy.clone())
    }

    /// Give every session, in every tab, the size its pane now has.
    fn relayout(&mut self) {
        if let Some(area) = self.pane_area() {
            for (pane, rect) in self.tabs.all_rects(area) {
                if let Some(terminal) = self.sessions.get_mut(&pane) {
                    let (cols, rows) = pointer::inner_size(rect);
                    terminal.resize(cols, rows);
                }
            }
        }
        self.request_redraw();
    }

    /// Open a tab running the configured shell.
    fn new_tab(&mut self) {
        let id = self.tabs.new_tab();
        self.start_session(id, "open a tab");
    }

    /// Split the focused pane; a pane too small to split is left alone.
    fn split(&mut self, axis: Axis) {
        let Some(area) = self.pane_area() else {
            return;
        };
        if let Some(id) = self.tabs.split(axis, area) {
            self.start_session(id, "split the pane");
        }
    }

    /// Start the session for a pane that was just added to `tabs`. When it
    /// cannot start, the pane is taken back out, which restores the previous
    /// tab and focus.
    fn start_session(&mut self, pane: PaneId, what: &str) {
        let config = self.config.clone();
        let started = match self.rect_of(pane) {
            Some(rect) => self.spawn_in(&config, rect),
            None => Err("the window is not ready".to_string()),
        };
        match started {
            Ok(terminal) => {
                self.sessions.insert(pane, terminal);
                self.relayout();
            }
            Err(err) => {
                eprintln!("myterm: could not {what}: {err}");
                self.tabs.close_pane(pane);
                self.relayout();
            }
        }
    }

    /// Remove a pane. `kill` ends its session; a session that already ended
    /// on its own needs no kill. Closing the last pane exits the application.
    fn close_pane(&mut self, event_loop: &ActiveEventLoop, pane: PaneId, kill: bool) {
        if let Some(mut terminal) = self.sessions.remove(&pane) {
            if kill {
                terminal.shutdown();
            }
        }
        match self.tabs.close_pane(pane) {
            Closed::Last => event_loop.exit(),
            Closed::Tab | Closed::Pane => self.relayout(),
            Closed::Unknown => {}
        }
    }

    /// Close every pane of the tab at `index`; the last tab closing exits.
    pub fn close_tab(&mut self, event_loop: &ActiveEventLoop, index: usize) {
        for pane in self.tabs.panes_of(index) {
            self.close_pane(event_loop, pane, true);
        }
    }

    fn run_action(&mut self, event_loop: &ActiveEventLoop, action: Action) {
        match action {
            Action::NewTab => self.new_tab(),
            Action::ClosePane => {
                if let Some(pane) = self.tabs.focused() {
                    self.close_pane(event_loop, pane, true);
                }
            }
            Action::NextTab => self.tabs.next(),
            Action::PreviousTab => self.tabs.previous(),
            Action::SelectTab(index) => {
                self.tabs.select(index);
            }
            Action::Split(axis) => self.split(axis),
            Action::ToggleSplit => {
                if let Some(area) = self.pane_area() {
                    if self.tabs.toggle_split(area) {
                        self.relayout();
                    }
                }
            }
            Action::Copy => self.copy_selection(),
            Action::Paste => self.paste(),
            Action::Broadcast => {
                self.broadcast = match self.broadcast_on() {
                    true => None,
                    false => Some((self.tabs.active_index(), self.tabs.len())),
                };
            }
            Action::FocusPane(dir) => {
                if let Some(area) = self.pane_area() {
                    self.tabs.focus_direction(dir, area);
                }
            }
            Action::ResizePane(dir) => {
                if let Some(area) = self.pane_area() {
                    let step = match dir {
                        myterm_core::layout::Direction::Left
                        | myterm_core::layout::Direction::Right => RESIZE_COLS,
                        _ => RESIZE_ROWS,
                    };
                    if self.tabs.resize_focused(dir, step, area) {
                        self.relayout();
                    }
                }
            }
        }
        self.request_redraw();
    }

    /// Put the selected text of the focused pane on the clipboard.
    fn copy_selection(&mut self) {
        let Some(text) = self.focused_terminal().and_then(|t| t.selection_text()) else {
            return;
        };
        if let Err(err) = self.clipboard.set_text(&text) {
            eprintln!("myterm: could not copy to the clipboard: {err}");
        }
    }

    /// Whether typing goes to every pane of the active tab.
    fn broadcast_on(&self) -> bool {
        self.broadcast == Some((self.tabs.active_index(), self.tabs.len()))
    }

    /// The panes that receive typed input: all of the active tab while
    /// broadcasting, otherwise only the focused one.
    fn input_panes(&self) -> Vec<PaneId> {
        if self.broadcast_on() {
            self.tabs.active_layout().panes()
        } else {
            self.tabs.focused().into_iter().collect()
        }
    }

    /// Type the clipboard's text into the focused pane.
    fn paste(&mut self) {
        let text = match self.clipboard.get_text() {
            Ok(text) => text,
            Err(err) => {
                eprintln!("myterm: could not read the clipboard: {err}");
                return;
            }
        };
        let bytes = clipboard::paste_bytes(&text);
        if bytes.is_empty() {
            return;
        }
        for pane in self.input_panes() {
            if let Some(terminal) = self.sessions.get_mut(&pane) {
                let bracketed = terminal.modes().bracketed_paste;
                terminal.typed();
                terminal.write(&clipboard::bracket(bytes.clone(), bracketed));
            }
        }
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn resize(&mut self, size: winit::dpi::PhysicalSize<u32>) {
        let Some(renderer) = &mut self.renderer else {
            return;
        };
        renderer.resize(size);
        self.relayout();
    }

    /// The full-window screen of whichever overlay is open, if any.
    fn overlay_screen(&self, cols: usize, rows: usize) -> Option<Grid> {
        if let (false, Some(prompt)) = (self.welcome, &self.update) {
            return Some(prompt.render(cols, rows));
        }
        if self.welcome {
            let shell = self.config.resolved_shell();
            let path = Config::default_path();
            return Some(myterm_core::welcome::render(
                myterm_core::setup::TargetOs::current().label(),
                &shell,
                &path.display().to_string(),
                default_terminal_supported() && !default_terminal_is_set(),
                &self.keymap,
                cols,
                rows,
            ));
        }
        if self.help {
            return Some(myterm_core::help::render(
                &self.keymap,
                &Config::default_path().display().to_string(),
                cols,
                rows,
            ));
        }
        match (&self.setup, &self.picker) {
            (Some(menu), _) => Some(menu.render(cols, rows)),
            (None, Some(picker)) => Some(picker.render(cols, rows)),
            (None, None) => None,
        }
    }

    fn redraw(&mut self) {
        let Some((cols, rows)) = self.cells() else {
            return;
        };
        let Some(area) = self.pane_area() else {
            return;
        };
        let overlay = self.overlay_screen(usize::from(cols), usize::from(rows));
        self.scrolling.set(false);
        let labels = self.tab_labels();
        let dragged_tab = self.dragged_tab();
        let headers = self.pane_headers(area);
        let preview = self.drop_preview();
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };

        let retry = if let Some(screen) = &overlay {
            // An overlay covers the whole window and hides the cursor.
            renderer.render(
                &[PaneView {
                    grid: screen,
                    cursor: None,
                    col: 0,
                    row: 0,
                    focus: Focus::Only,
                    inset: false,
                    scroll: None,
                }],
                &[],
                &[],
            )
        } else {
            if self.tabs.is_empty() {
                return;
            }
            let layout = self.tabs.active_layout();
            let focused = self.tabs.focused();
            let rects = layout.rects(area);
            let snapshots: Vec<Snapshot> = rects
                .iter()
                .filter_map(|(pane, rect)| {
                    let (grid, cursor, bar) = self.sessions.get(pane)?.snapshot();
                    Some((*rect, grid, cursor, Some(*pane) == focused, bar))
                })
                .collect();
            let several = snapshots.len() > 1;
            let cursor_on =
                blink::visible(self.config.cursor.blink, self.cursor_activity.elapsed());
            let broadcasting = self.broadcast == Some((self.tabs.active_index(), self.tabs.len()));
            let views: Vec<PaneView<'_>> = snapshots
                .iter()
                .map(|(rect, grid, cursor, is_focused, bar)| PaneView {
                    grid,
                    cursor: (*is_focused || broadcasting)
                        .then_some(*cursor)
                        .flatten()
                        .filter(|_| cursor_on),
                    col: usize::from(rect.col),
                    row: usize::from(rect.row),
                    focus: match (several, is_focused) {
                        (false, _) => Focus::Only,
                        (true, true) => Focus::Active,
                        (true, false) if broadcasting => Focus::Active,
                        (true, false) => Focus::Inactive,
                    },
                    inset: true,
                    scroll: *bar,
                })
                .collect();

            let mut rules = Vec::new();
            let mut runs = Vec::new();
            runs.extend(chrome::tab_bar_dragging(
                usize::from(cols),
                &labels,
                self.tabs.active_index(),
                dragged_tab,
            ));
            runs.extend(chrome::tab_dots(
                usize::from(cols),
                &labels,
                self.tabs.active_index(),
            ));
            runs.extend(headers);
            runs.extend(preview.map(chrome::drop_zone));
            rules.extend(chrome::dividers(&layout.dividers(area)));
            renderer.render(&views, &runs, &rules)
        };
        // The surface was recreated and nothing was painted: draw again.
        if retry {
            self.request_redraw();
        }
    }

    /// Text the input method finished composing, such as `~` from a dead key.
    fn on_ime_commit(&mut self, text: &str) {
        let covered = self.welcome
            || self.update.is_some()
            || self.setup.is_some()
            || self.picker.is_some()
            || self.help;
        if covered || text.is_empty() {
            return;
        }
        self.cursor_activity = std::time::Instant::now();
        for pane in self.input_panes() {
            if let Some(terminal) = self.sessions.get_mut(&pane) {
                terminal.typed();
                terminal.write(text.as_bytes());
            }
        }
    }

    fn on_key(&mut self, event_loop: &ActiveEventLoop, event: &KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }
        self.cursor_activity = std::time::Instant::now();

        if self.welcome {
            self.on_welcome_key(event);
            self.show_waiting_update();
            return;
        }
        if self.update.is_some() {
            self.on_update_key(event);
            return;
        }
        let command = shortcuts::chord_of(&event.logical_key, self.modifiers)
            .and_then(|chord| self.keymap.lookup(&chord));
        if command == Some(Command::Settings) && !event.repeat {
            self.open_settings(event_loop);
            return;
        }
        if command == Some(Command::Help) && !event.repeat {
            self.toggle_help();
            return;
        }
        if self.help {
            self.on_help_key(event);
            self.show_waiting_update();
            return;
        }
        if command == Some(Command::CheckUpdates) {
            if self.picker.is_none() && self.setup.is_none() && !event.repeat {
                updater::spawn_check(self.proxy.clone(), true);
            }
            return;
        }
        if command == Some(Command::ShellPicker) {
            self.toggle_picker();
            return;
        }
        if command == Some(Command::SetupMenu) {
            self.toggle_setup();
            return;
        }
        if self.setup.is_some() {
            self.on_setup_key(event);
            self.show_waiting_update();
            return;
        }
        if self.picker.is_some() {
            self.on_picker_key(event);
            self.show_waiting_update();
            return;
        }

        if let Some(action) = shortcuts::action_for(
            &event.logical_key,
            self.modifiers,
            cfg!(target_os = "macos"),
            &self.keymap,
        ) {
            // Holding the keys must not open tab after tab or split again and again.
            let once = matches!(
                action,
                Action::NewTab | Action::ClosePane | Action::Split(_) | Action::Paste
            );
            if !(event.repeat && once) {
                self.run_action(event_loop, action);
            }
            return;
        }

        let text = event.text.as_ref().map(|t| t.as_str());
        let app_cursor = self
            .focused_terminal()
            .is_some_and(|t| t.modes().app_cursor_keys);
        if let Some(bytes) = keys::encode(&event.logical_key, text, self.modifiers, app_cursor) {
            for pane in self.input_panes() {
                if let Some(terminal) = self.sessions.get_mut(&pane) {
                    terminal.typed();
                    terminal.write(&bytes);
                }
            }
        }
    }
}

fn is_character(key: &Key, wanted: char) -> bool {
    matches!(key, Key::Character(text) if text.chars().next().is_some_and(|c| c.eq_ignore_ascii_case(&wanted)))
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            self.init(event_loop);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Wake => {
                self.cursor_activity = std::time::Instant::now();
                self.settle =
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(SETTLE_MS));
                self.request_redraw();
            }
            UserEvent::UpdateFound(found) => {
                if self.update.is_some() {
                    // Already looking at an update screen; leave it alone.
                } else if self.welcome || self.help || self.picker.is_some() || self.setup.is_some()
                {
                    self.update_waiting = Some(*found);
                } else {
                    self.show_update(*found);
                }
            }
            UserEvent::UpdateUpToDate => {
                if self.update.is_none() {
                    self.update = Some(UpdatePrompt::up_to_date(updater::current_version()));
                    self.request_redraw();
                }
            }
            UserEvent::UpdateCheckFailed(message) => {
                if self.update.is_none() {
                    let mut prompt = UpdatePrompt::up_to_date(updater::current_version());
                    prompt.failed(message);
                    self.update = Some(prompt);
                    self.request_redraw();
                }
            }
            UserEvent::UpdateDownloaded(path) => self.hand_over(event_loop, path),
            UserEvent::UpdateDownloadFailed(message) => self.update_failed(message),
            UserEvent::Exit(id) => {
                // A session replaced by a shell switch, or closed from the
                // keyboard, also reports here; only a live session closes its pane.
                let pane = self
                    .sessions
                    .iter()
                    .find(|(_, terminal)| terminal.id() == id)
                    .map(|(pane, _)| *pane);
                if let Some(pane) = pane {
                    self.close_pane(event_loop, pane, false);
                }
            }
        }
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: winit::event::StartCause) {
        if matches!(cause, winit::event::StartCause::ResumeTimeReached { .. }) {
            self.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = std::time::Instant::now();
        if self.settle.is_some_and(|at| at <= now) {
            self.settle = None;
        }
        if self.bar_until.is_some_and(|at| at <= now) {
            self.bar_until = None;
            self.request_redraw();
        }
        let step = self
            .scrolling
            .get()
            .then(|| now + std::time::Duration::from_millis(MARQUEE_STEP_MS as u64));
        let blink = self
            .config
            .cursor
            .blink
            .then(|| now + blink::until_next_change(self.cursor_activity.elapsed()));
        let autoscroll = self.autoscroll(now);
        let next = [step, self.settle, blink, self.bar_until, autoscroll]
            .into_iter()
            .flatten()
            .min();
        event_loop.set_control_flow(match next {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if let Some(window) = self.settings.as_mut().filter(|w| w.id() == window_id) {
            match window.on_event(&event) {
                Outcome::None => {}
                Outcome::Close => self.settings = None,
                Outcome::Act(action) => self.run_settings_action(action),
            }
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                for terminal in self.sessions.values_mut() {
                    terminal.shutdown();
                }
                event_loop.exit();
            }
            WindowEvent::Resized(size) => self.resize(size),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_scale(scale_factor);
                }
                self.relayout();
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            WindowEvent::KeyboardInput { event, .. } => self.on_key(event_loop, &event),
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => self.on_ime_commit(&text),
            WindowEvent::CursorMoved { position, .. } => {
                self.on_cursor_moved(position.x, position.y)
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.on_mouse_button(event_loop, state, button)
            }
            WindowEvent::MouseWheel { delta, .. } => self.on_wheel(delta),
            _ => {}
        }
    }
}

/// Whether this system lets myTerm be set as the default terminal: Linux with
/// the desktop entry installed, which is what the preference list refers to.
fn default_terminal_supported() -> bool {
    cfg!(target_os = "linux")
        && myterm_core::default_terminal::entry_installed(
            &myterm_core::default_terminal::data_dirs(),
        )
}

fn current_desktops() -> String {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()
}

fn default_terminal_is_set() -> bool {
    myterm_core::default_terminal::user_config_dir()
        .is_some_and(|dir| myterm_core::default_terminal::is_default(&dir, &current_desktops()))
}

/// Make myTerm the default terminal, or give that back to the next one.
fn set_default_terminal(on: bool) -> std::io::Result<()> {
    use myterm_core::default_terminal as dt;
    let dir = dt::user_config_dir().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "no configuration directory")
    })?;
    if on {
        dt::make_default(&dir, &current_desktops())
    } else {
        dt::clear_default(&dir, &current_desktops())
    }
}

/// The config for the first tab: with `-e`, the command takes the place of the
/// shell. Later tabs keep using the configured shell.
fn first_tab_config(config: &Config, command: Option<Vec<String>>) -> Config {
    let mut config = config.clone();
    if let Some(mut command) = command {
        config.shell = Some(command.remove(0));
        config.shell_args = command;
    }
    config
}

/// Read the command line. Exits for `--help`, `--version` and bad input.
fn read_command_line() -> myterm_core::cli::Cli {
    use myterm_core::cli;
    let parsed = match cli::parse(std::env::args().skip(1)) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("myterm: {err}\n\n{}", cli::USAGE);
            std::process::exit(2);
        }
    };
    if parsed.help {
        print!("{}", cli::USAGE);
        std::process::exit(0);
    }
    if parsed.version {
        println!("myterm {}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
    }
    parsed
}

/// Keeps Mesa's EGL swap interval at zero for this process.
///
/// wgpu's GL backend on Linux only offers `Fifo` and never sets a swap
/// interval, so Mesa's Wayland platform makes `eglSwapBuffers` wait for the
/// compositor's frame callback. A window on another workspace gets none: the
/// event loop stops answering pings and the desktop reports the app as not
/// responding. Mesa reads `vblank_mode` when it sets up the display, so this
/// runs first, while the process is still single-threaded. A value the user
/// chose is left alone; the marker keeps ours out of the shells we start.
fn unthrottle_egl() {
    if cfg!(target_os = "linux") && std::env::var_os("vblank_mode").is_none() {
        std::env::set_var("vblank_mode", "0");
        std::env::set_var(myterm_core::pty::UNTHROTTLED_EGL_MARKER, "1");
    }
}

/// Route stdout/stderr to the console that started us, if there is one.
///
/// The GUI subsystem starts with no console and null standard handles, so
/// `println!` and `eprintln!` would otherwise vanish. Launched from a launcher
/// there is no parent console and this does nothing, so no window appears.
#[cfg(windows)]
fn attach_parent_console() {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
        STD_OUTPUT_HANDLE,
    };

    // SAFETY: plain Win32 calls; the handles opened below are leaked on
    // purpose because they must stay valid for the life of the process.
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        for id in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let current = GetStdHandle(id);
            // Redirected output (a pipe or file) already has a valid handle.
            if !current.is_null() && current != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE
            {
                continue;
            }
            if let Ok(out) = std::fs::OpenOptions::new().write(true).open("CONOUT$") {
                SetStdHandle(id, out.into_raw_handle());
            }
        }
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    attach_parent_console();
    unthrottle_egl();
    let cli = read_command_line();
    // Fail early on a directory that is not there, instead of opening a window
    // whose shell then starts somewhere else.
    if let Some(dir) = cli.working_directory.as_ref().filter(|d| !d.is_dir()) {
        eprintln!("myterm: {} is not a directory", dir.display());
        std::process::exit(2);
    }
    let config = Config::load_default();
    if cli.shortcuts {
        let (keymap, problems) = Keymap::new(cfg!(target_os = "macos"), &config.keys);
        print!("{}", keymap.report(&problems));
        std::process::exit(i32::from(!problems.is_empty()));
    }
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let mut app = App::new(config, proxy);
    app.first_command = cli.command;
    app.first_dir = cli.working_directory;
    app.app_id = cli.app_id;
    app.title = cli.title;
    event_loop.run_app(&mut app)?;
    if app.fatal {
        std::process::exit(1);
    }
    Ok(())
}
