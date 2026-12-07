//! Terminal session: a PTY child process bridged to a VT parser.
//!
//! Output is read on a dedicated thread, parsed into a [`Grid`], and the UI is
//! woken through a winit user event so rendering stays event-driven.

use std::io::Read;
use std::sync::{Arc, Mutex};

use myterm_core::{Config, Grid, PtySession, VtParser};
use winit::event_loop::EventLoopProxy;

/// Events sent from background threads back to the winit event loop.
#[derive(Debug, Clone, PartialEq)]
pub enum UserEvent {
    /// New terminal output is ready to be drawn.
    Wake,
    /// The session with this id ended. Sessions replaced by a shell switch
    /// also report here, so the application must ignore stale ids.
    Exit(u64),
    /// A newer version exists.
    UpdateFound(Box<myterm_update::Available>),
    /// A manual check found nothing newer.
    UpdateUpToDate,
    /// A manual check could not reach the server.
    UpdateCheckFailed(String),
    /// The installer was downloaded and verified; it is at this path.
    UpdateDownloaded(std::path::PathBuf),
    UpdateDownloadFailed(String),
}

/// A running terminal session.
pub struct Terminal {
    id: u64,
    /// Short name of the shell, for the tab bar.
    label: String,
    /// Last size given to the PTY, so an unchanged size is not sent again.
    size: (u16, u16),
    pty: PtySession,
    parser: Arc<Mutex<VtParser>>,
}

impl Terminal {
    /// Spawn the configured shell and begin streaming its output.
    pub fn spawn(
        id: u64,
        config: &Config,
        cols: u16,
        rows: u16,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, String> {
        let shell = config.resolved_shell();
        let env = config.shell_env();
        let (pty, reader) = PtySession::spawn(&shell, &config.shell_args, cols, rows, &env)
            .map_err(|err| format!("failed to spawn shell: {err}"))?;

        let parser = Arc::new(Mutex::new(VtParser::new(
            cols as usize,
            rows as usize,
            config.scrollback,
        )));
        let shared = Arc::clone(&parser);

        std::thread::Builder::new()
            .name("myterm-pty-reader".to_string())
            .spawn(move || read_loop(id, reader, shared, proxy))
            .map_err(|err| format!("failed to start reader thread: {err}"))?;

        let label = std::path::Path::new(&shell)
            .file_stem()
            .map_or_else(|| shell.clone(), |name| name.to_string_lossy().into_owned());
        Ok(Self {
            id,
            label,
            size: (cols, rows),
            pty,
            parser,
        })
    }

    /// Identifier used to match this session's [`UserEvent::Exit`].
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Short name of the shell running here, such as `zsh`.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Send raw bytes (already encoded as terminal input) to the child.
    pub fn write(&mut self, data: &[u8]) {
        if let Err(err) = self.pty.write_all(data) {
            eprintln!("myterm: failed to write to pty: {err}");
        }
    }

    /// Resize both the PTY and the screen grid.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        if self.size == (cols, rows) {
            return;
        }
        self.size = (cols, rows);
        if let Err(err) = self.pty.resize(cols, rows) {
            eprintln!("myterm: failed to resize pty: {err}");
        }
        if let Ok(mut parser) = self.parser.lock() {
            parser.grid_mut().resize(cols as usize, rows as usize);
        }
    }

    /// Copy the visible screen and cursor for rendering. The scrollback is not
    /// copied: it is not drawn, and cloning it cost over 10 ms per frame.
    pub fn snapshot(&self) -> (Grid, (usize, usize)) {
        let parser = self
            .parser
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        (parser.grid().clone_visible(), parser.grid().cursor())
    }

    /// Terminate the child process.
    pub fn shutdown(&mut self) {
        if let Err(err) = self.pty.kill() {
            eprintln!("myterm: failed to kill child: {err}");
        }
    }
}

fn read_loop(
    id: u64,
    mut reader: myterm_core::PtyReader,
    parser: Arc<Mutex<VtParser>>,
    proxy: EventLoopProxy<UserEvent>,
) {
    let mut buffer = [0u8; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                {
                    let mut parser = parser
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    parser.feed(&buffer[..read]);
                }
                if proxy.send_event(UserEvent::Wake).is_err() {
                    return;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let _ = proxy.send_event(UserEvent::Exit(id));
}
