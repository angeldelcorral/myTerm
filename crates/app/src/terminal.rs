//! Terminal session: a PTY child process bridged to a VT parser.
//!
//! Output is read on a dedicated thread, parsed into a [`Grid`], and the UI is
//! woken through a winit user event so rendering stays event-driven.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::sync::{Arc, Mutex};

use myterm_core::modes::TermModes;
use myterm_core::mouse::MouseModes;
use myterm_core::selection::Point;
use myterm_core::{Config, Granularity, Grid, PtySession, ScrollView, Selection, VtParser};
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
    /// How far the pane is scrolled back into its history.
    view: RefCell<ScrollView>,
    selection: Cell<Option<Selection>>,
    /// Whether the alternate screen was shown when last looked at.
    was_alt: Cell<bool>,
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
            view: RefCell::new(ScrollView::default()),
            selection: Cell::new(None),
            was_alt: Cell::new(false),
        })
    }

    /// Identifier used to match this session's [`UserEvent::Exit`].
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The text for this session's tab: the title its program set, else its
    /// working directory, else the shell's name.
    pub fn tab_title(&self) -> String {
        let (title, reported) = {
            let parser = self.lock();
            (
                parser.title().map(str::to_string),
                parser.cwd().map(str::to_string),
            )
        };
        let cwd = reported.or_else(|| self.pty.process_id().and_then(process_cwd));
        let home = std::env::var("HOME").ok();
        tab_title(
            title.as_deref(),
            cwd.as_deref(),
            home.as_deref(),
            &self.label,
        )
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

    /// Copy what the pane shows, for rendering: the live screen, or the history
    /// when scrolled back, with the selection drawn reversed. Only the visible
    /// rows are copied: cloning the whole history cost over 10 ms per frame.
    pub fn snapshot(&self) -> (Grid, Option<(usize, usize)>) {
        let parser = self.lock();
        let grid = parser.grid();
        let mut view = self.view.borrow_mut();
        // The screen under a selection or a scrolled view just changed.
        if self.was_alt.replace(grid.is_alt()) != grid.is_alt() {
            view.reset();
            self.selection.set(None);
        }
        view.sync(grid);
        let (shown, cursor) = grid.view_selected(view.offset(), self.selection.get().as_ref());
        let cursor = cursor.filter(|_| parser.modes().cursor_visible);
        (shown, cursor)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, VtParser> {
        self.parser
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The other modes the program running here asked for.
    pub fn modes(&self) -> TermModes {
        self.lock().modes()
    }

    /// True while the alternate screen is shown (vim, less, tmux...).
    pub fn is_alt(&self) -> bool {
        self.lock().grid().is_alt()
    }

    /// The mouse reporting the program running here asked for.
    pub fn mouse_modes(&self) -> MouseModes {
        self.lock().mouse_modes()
    }

    /// Scroll the history: positive `lines` go towards older output.
    pub fn scroll_lines(&self, lines: i32) {
        let parser = self.lock();
        let mut view = self.view.borrow_mut();
        let amount = lines.unsigned_abs() as usize;
        if lines > 0 {
            view.scroll_back(amount, parser.grid());
        } else {
            view.scroll_forward(amount, parser.grid());
        }
    }

    /// The user typed or pasted: show the live screen and drop the selection.
    pub fn typed(&self) {
        self.view.borrow_mut().reset();
        self.selection.set(None);
    }

    /// The text at a cell of what is shown now.
    fn point_at(&self, row: usize, col: usize) -> Point {
        let parser = self.lock();
        let view = self.view.borrow();
        let top = parser.grid().abs_row(0) - view.offset() as u64;
        (top + row as u64, col)
    }

    pub fn begin_selection(&self, row: usize, col: usize, granularity: Granularity) {
        let at = self.point_at(row, col);
        self.selection.set(Some(Selection::new(at, granularity)));
    }

    pub fn extend_selection(&self, row: usize, col: usize) {
        let at = self.point_at(row, col);
        if let Some(mut selection) = self.selection.get() {
            selection.extend(at);
            self.selection.set(Some(selection));
        }
    }

    /// The button was released: a plain click selected nothing, so drop it.
    pub fn finish_selection(&self) {
        if self.selection.get().is_some_and(|s| s.is_empty()) {
            self.selection.set(None);
        }
    }

    /// The selected text, if any is selected.
    pub fn selection_text(&self) -> Option<String> {
        let selection = self.selection.get()?;
        let text = self.lock().grid().selection_text(&selection);
        (!text.is_empty()).then_some(text)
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

/// Pick the tab text: a program's title beats the directory, which beats the
/// shell's name. A directory under `home` is written with a leading `~`.
fn tab_title(title: Option<&str>, cwd: Option<&str>, home: Option<&str>, shell: &str) -> String {
    if let Some(title) = title.filter(|t| !t.is_empty()) {
        return title.to_string();
    }
    let Some(cwd) = cwd.filter(|c| !c.is_empty()) else {
        return shell.to_string();
    };
    if let Some(home) = home.filter(|h| !h.is_empty() && *h != "/") {
        if cwd == home {
            return "~".to_string();
        }
        if let Some(rest) = cwd.strip_prefix(home).filter(|r| r.starts_with('/')) {
            return format!("~{rest}");
        }
    }
    cwd.to_string()
}

/// The working directory of a process, where the system exposes it.
#[cfg(target_os = "linux")]
fn process_cwd(pid: u32) -> Option<String> {
    std::fs::read_link(format!("/proc/{pid}/cwd"))
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
}

#[cfg(not(target_os = "linux"))]
fn process_cwd(_pid: u32) -> Option<String> {
    None
}

#[cfg(test)]
mod title_tests {
    use super::tab_title;

    #[test]
    fn a_program_title_wins() {
        assert_eq!(
            tab_title(Some("vim a.rs"), Some("/x"), None, "zsh"),
            "vim a.rs"
        );
    }

    #[test]
    fn the_directory_is_used_without_a_title() {
        assert_eq!(
            tab_title(None, Some("/srv/app"), Some("/home/u"), "zsh"),
            "/srv/app"
        );
        assert_eq!(
            tab_title(Some(""), Some("/srv/app"), None, "zsh"),
            "/srv/app"
        );
    }

    #[test]
    fn home_is_abbreviated() {
        let home = Some("/home/u");
        assert_eq!(tab_title(None, Some("/home/u"), home, "zsh"), "~");
        assert_eq!(
            tab_title(None, Some("/home/u/src/x"), home, "zsh"),
            "~/src/x"
        );
        assert_eq!(
            tab_title(None, Some("/home/user2"), home, "zsh"),
            "/home/user2"
        );
    }

    #[test]
    fn the_shell_name_is_the_last_resort() {
        assert_eq!(tab_title(None, None, Some("/home/u"), "zsh"), "zsh");
    }
}
