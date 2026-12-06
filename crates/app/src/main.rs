//! myTerm: a fast, native, cross-platform terminal emulator.

mod renderer;
mod terminal;

use std::sync::Arc;

use myterm_core::Config;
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
        let renderer = match Renderer::new(
            Arc::clone(&window),
            display,
            self.config.font.size,
            self.theme,
        ) {
            Ok(renderer) => renderer,
            Err(err) => {
                self.fail(event_loop, &format!("failed to initialize renderer: {err}"));
                return;
            }
        };

        let (cols, rows) = grid_size(window.inner_size(), renderer.cell_size());
        let terminal = match Terminal::spawn(&self.config, cols, rows, self.proxy.clone()) {
            Ok(terminal) => terminal,
            Err(err) => {
                self.fail(event_loop, &err);
                return;
            }
        };

        self.window = Some(window);
        self.renderer = Some(renderer);
        self.terminal = Some(terminal);
        self.request_redraw();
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
        renderer.render(&grid, cursor);
    }

    fn on_key(&mut self, event: &KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }

        let ctrl = self.modifiers.control_key();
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
            UserEvent::Exit => event_loop.exit(),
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
