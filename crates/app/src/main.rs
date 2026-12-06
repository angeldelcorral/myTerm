//! myTerm: a fast, native, cross-platform terminal emulator.

mod renderer;
mod terminal;

use std::sync::Arc;

use myterm_core::{command_line, Config, SetupAction, SetupMenu, ShellPicker};
use renderer::{grid_size, Renderer, Theme};
use terminal::{Terminal, UserEvent};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

/// Application state driven by winit's `ApplicationHandler`.
struct App {
    config: Config,
    theme: Theme,
    proxy: EventLoopProxy<UserEvent>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    terminal: Option<Terminal>,
    /// Shell menu overlay; while open it receives all keyboard input.
    picker: Option<ShellPicker>,
    /// Install menu for oh-my-zsh / oh-my-posh; mutually exclusive with `picker`.
    setup: Option<SetupMenu>,
    /// First-run welcome screen; it takes all keyboard input while shown.
    welcome: bool,
    /// Id given to the next spawned session.
    next_session_id: u64,
    modifiers: ModifiersState,
    /// Set when startup failed, so `main` can exit with a non-zero status.
    fatal: bool,
}

impl App {
    fn new(config: Config, proxy: EventLoopProxy<UserEvent>) -> Self {
        let theme = Theme::from_config(&config.theme);
        Self {
            config,
            theme,
            proxy,
            window: None,
            renderer: None,
            terminal: None,
            picker: None,
            setup: None,
            welcome: false,
            next_session_id: 0,
            modifiers: ModifiersState::default(),
            fatal: false,
        }
    }

    /// Record a startup failure and stop the event loop.
    fn fail(&mut self, event_loop: &ActiveEventLoop, message: &str) {
        eprintln!("myterm: {message}");
        self.fatal = true;
        event_loop.exit();
    }

    fn init(&mut self, event_loop: &ActiveEventLoop) {
        let attributes = Window::default_attributes()
            .with_title(self.config.window.title.clone())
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
        let renderer =
            match Renderer::new(Arc::clone(&window), display, &self.config.font, self.theme) {
                Ok(renderer) => renderer,
                Err(err) => {
                    self.fail(event_loop, &format!("failed to initialize renderer: {err}"));
                    return;
                }
            };

        let (cols, rows) = grid_size(window.inner_size(), renderer.cell_size());
        let terminal = match Terminal::spawn(
            self.take_session_id(),
            &self.config,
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

        self.window = Some(window);
        self.renderer = Some(renderer);
        self.terminal = Some(terminal);
        self.welcome = Config::is_first_run(&Config::default_path());
        self.request_redraw();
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
        if is_character(&event.logical_key, 's') {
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

    /// Open the install menu, or close it when already open.
    fn toggle_setup(&mut self) {
        self.picker = None;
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
                if let Some(terminal) = &mut self.terminal {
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

    /// Replace the running session with a new one using `shell`.
    ///
    /// The new session starts first so a failure keeps the current one.
    /// Returns whether the switch happened.
    fn switch_shell(&mut self, shell: &str) -> bool {
        let (Some(window), Some(renderer)) = (&self.window, &self.renderer) else {
            return false;
        };
        let (cols, rows) = grid_size(window.inner_size(), renderer.cell_size());
        let mut config = self.config.clone();
        config.shell = Some(shell.to_string());
        let id = self.take_session_id();
        match Terminal::spawn(id, &config, cols, rows, self.proxy.clone()) {
            Ok(terminal) => {
                if let Some(mut old) = self.terminal.replace(terminal) {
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

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn resize(&mut self, size: winit::dpi::PhysicalSize<u32>) {
        let (Some(renderer), Some(terminal)) = (&mut self.renderer, &mut self.terminal) else {
            return;
        };
        renderer.resize(size);
        let (cols, rows) = grid_size(size, renderer.cell_size());
        terminal.resize(cols, rows);
        self.request_redraw();
    }

    fn redraw(&mut self) {
        let (Some(renderer), Some(terminal)) = (&mut self.renderer, &self.terminal) else {
            return;
        };
        let (grid, cursor) = terminal.snapshot();
        if self.welcome {
            let shell = self.config.resolved_shell();
            let path = Config::default_path();
            let screen = myterm_core::welcome::render(
                myterm_core::setup::TargetOs::current().label(),
                &shell,
                &path.display().to_string(),
                grid.cols(),
                grid.rows(),
            );
            renderer.render(&screen, (usize::MAX, 0));
            return;
        }
        match (&self.setup, &self.picker) {
            (Some(menu), _) => {
                renderer.render(&menu.render(grid.cols(), grid.rows()), (usize::MAX, 0));
            }
            (None, Some(picker)) => {
                // Off-screen cursor row hides the block cursor behind the menu.
                renderer.render(&picker.render(grid.cols(), grid.rows()), (usize::MAX, 0));
            }
            (None, None) => renderer.render(&grid, cursor),
        }
    }

    fn on_key(&mut self, event: &KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }

        if self.welcome {
            self.on_welcome_key(event);
            return;
        }
        let ctrl = self.modifiers.control_key();
        if ctrl && self.modifiers.shift_key() && is_character(&event.logical_key, 's') {
            self.toggle_picker();
            return;
        }
        if ctrl && self.modifiers.shift_key() && is_character(&event.logical_key, 'i') {
            self.toggle_setup();
            return;
        }
        if self.setup.is_some() {
            self.on_setup_key(event);
            return;
        }
        if self.picker.is_some() {
            self.on_picker_key(event);
            return;
        }
        let Some(terminal) = &mut self.terminal else {
            return;
        };

        if ctrl {
            if let Key::Character(text) = &event.logical_key {
                if let Some(ch) = text.chars().next() {
                    if let Some(code) = control_code(ch) {
                        terminal.write(&[code]);
                    }
                }
            }
            return;
        }

        match &event.logical_key {
            Key::Named(NamedKey::Enter) => terminal.write(b"\r"),
            Key::Named(NamedKey::Backspace) => terminal.write(b"\x7f"),
            Key::Named(NamedKey::Tab) => terminal.write(b"\t"),
            Key::Named(NamedKey::Escape) => terminal.write(b"\x1b"),
            Key::Named(NamedKey::ArrowUp) => terminal.write(b"\x1b[A"),
            Key::Named(NamedKey::ArrowDown) => terminal.write(b"\x1b[B"),
            Key::Named(NamedKey::ArrowRight) => terminal.write(b"\x1b[C"),
            Key::Named(NamedKey::ArrowLeft) => terminal.write(b"\x1b[D"),
            Key::Named(NamedKey::Home) => terminal.write(b"\x1b[H"),
            Key::Named(NamedKey::End) => terminal.write(b"\x1b[F"),
            Key::Named(NamedKey::PageUp) => terminal.write(b"\x1b[5~"),
            Key::Named(NamedKey::PageDown) => terminal.write(b"\x1b[6~"),
            Key::Named(NamedKey::Delete) => terminal.write(b"\x1b[3~"),
            Key::Named(NamedKey::Insert) => terminal.write(b"\x1b[2~"),
            _ => {
                if let Some(text) = &event.text {
                    terminal.write(text.as_bytes());
                }
            }
        }
    }
}

fn is_character(key: &Key, wanted: char) -> bool {
    matches!(key, Key::Character(text) if text.chars().next().is_some_and(|c| c.eq_ignore_ascii_case(&wanted)))
}

fn control_code(ch: char) -> Option<u8> {
    match ch {
        'a'..='z' => Some(ch as u8 - b'a' + 1),
        'A'..='Z' => Some(ch as u8 - b'A' + 1),
        '[' => Some(0x1b),
        '\\' => Some(0x1c),
        ']' => Some(0x1d),
        '^' => Some(0x1e),
        '_' => Some(0x1f),
        '@' | ' ' => Some(0x00),
        _ => None,
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            self.init(event_loop);
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Wake => self.request_redraw(),
            UserEvent::Exit(id) => {
                // A session replaced by a shell switch also ends; ignore it.
                if self.terminal.as_ref().is_some_and(|t| t.id() == id) {
                    event_loop.exit();
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                if let Some(terminal) = &mut self.terminal {
                    terminal.shutdown();
                }
                event_loop.exit();
            }
            WindowEvent::Resized(size) => self.resize(size),
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            WindowEvent::KeyboardInput { event, .. } => self.on_key(&event),
            _ => {}
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::load_default();
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let mut app = App::new(config, proxy);
    event_loop.run_app(&mut app)?;
    if app.fatal {
        std::process::exit(1);
    }
    Ok(())
}
