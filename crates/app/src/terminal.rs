//! Terminal session: a PTY child process bridged to a VT parser.
//!
//! Output is read on a dedicated thread, parsed into a [`Grid`], and the UI is
//! woken through a winit user event so rendering stays event-driven.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::renderer::ScrollBar;

/// How long the scroll bar stays after the wheel stops.
pub const BAR_SHOWN: Duration = Duration::from_millis(1200);
use myterm_core::modes::TermModes;
use myterm_core::mouse::MouseModes;
use myterm_core::selection::Point;
use myterm_core::{
    Config, Granularity, Grid, PtySession, PtyWriter, ScrollView, Selection, VtParser,
};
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

/// What a tab says about its session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabLabel {
    /// The program running (or the shell's name when nothing else is known).
    Program(String),
    /// The folder the shell is in, with the home folder written as `~`.
    Folder(String),
}

/// A running terminal session.
pub struct Terminal {
    id: u64,
    /// Short name of the shell, for the tab bar.
    label: String,
    /// The last tab label and when it was looked up.
    label_cache: RefCell<Option<(std::time::Instant, TabLabel)>>,
    /// Last size given to the PTY, so an unchanged size is not sent again.
    size: (u16, u16),
    pty: PtySession,
    parser: Arc<Mutex<VtParser>>,
    /// How far the pane is scrolled back into its history.
    view: RefCell<ScrollView>,
    /// When the wheel last scrolled this pane's history.
    wheel_at: Cell<Option<Instant>>,
    selection: Cell<Option<Selection>>,
    /// Whether the alternate screen was shown when last looked at.
    was_alt: Cell<bool>,
}

impl Terminal {
    /// Spawn the configured shell and begin streaming its output.
    pub fn spawn(
        id: u64,
        config: &Config,
        cwd: Option<&std::path::Path>,
        cols: u16,
        rows: u16,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, String> {
        let shell = config.resolved_shell();
        let env = config.shell_env();
        let (pty, reader) = PtySession::spawn_in(&shell, &config.shell_args, cwd, cols, rows, &env)
            .map_err(|err| format!("failed to spawn shell: {err}"))?;

        let parser = Arc::new(Mutex::new(VtParser::new(
            cols as usize,
            rows as usize,
            config.scrollback,
        )));
        let shared = Arc::clone(&parser);
        let writer = pty.writer();

        std::thread::Builder::new()
            .name("myterm-pty-reader".to_string())
            .spawn(move || read_loop(id, reader, shared, writer, proxy))
            .map_err(|err| format!("failed to start reader thread: {err}"))?;

        let label = std::path::Path::new(&shell)
            .file_stem()
            .map_or_else(|| shell.clone(), |name| name.to_string_lossy().into_owned());
        Ok(Self {
            id,
            label,
            label_cache: RefCell::new(None),
            size: (cols, rows),
            pty,
            parser,
            view: RefCell::new(ScrollView::default()),
            wheel_at: Cell::new(None),
            selection: Cell::new(None),
            was_alt: Cell::new(false),
        })
    }

    /// Identifier used to match this session's [`UserEvent::Exit`].
    pub fn id(&self) -> u64 {
        self.id
    }

    /// What this session's tab should say: the program running in it, or else
    /// the folder it is in, or else the shell's name. Looked up at most twice a
    /// second, because it reads the process table.
    pub fn tab_label(&self) -> TabLabel {
        let now = std::time::Instant::now();
        if let Some((at, label)) = self.label_cache.borrow().as_ref() {
            if now.duration_since(*at) < std::time::Duration::from_millis(500) {
                return label.clone();
            }
        }
        let label = self.lookup_label();
        *self.label_cache.borrow_mut() = Some((now, label.clone()));
        label
    }

    fn lookup_label(&self) -> TabLabel {
        if let Some(program) = self.pty.foreground_program() {
            return TabLabel::Program(program);
        }
        let reported = self.lock().cwd().map(str::to_string);
        let cwd = reported.or_else(|| self.pty.process_id().and_then(process_cwd));
        match cwd.filter(|c| !c.is_empty()) {
            Some(cwd) => {
                let home = std::env::var("HOME").ok();
                TabLabel::Folder(myterm_core::tabtitle::display_path(&cwd, home.as_deref()))
            }
            None => TabLabel::Program(self.label.clone()),
        }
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
        // Lines are laid out again for a new width, so line numbers and the
        // place in the history no longer mean what they did.
        if self.size.0 != cols {
            self.selection.set(None);
            self.view.borrow_mut().reset();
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
    pub fn snapshot(&self) -> (Grid, Option<(usize, usize)>, Option<ScrollBar>) {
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
        // A full-screen program has no history to scroll.
        let bar = (!grid.is_alt() && grid.scrollback_len() > 0 && self.bar_visible()).then(|| {
            ScrollBar {
                history: grid.scrollback_len(),
                offset: view.offset(),
            }
        });
        (shown, cursor, bar)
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

    /// The scroll bar shows from a turn of the wheel until [`BAR_SHOWN`] passes.
    fn bar_visible(&self) -> bool {
        self.wheel_at
            .get()
            .is_some_and(|at| at.elapsed() < BAR_SHOWN)
    }

    /// Where the view sits in the history, or `None` when there is none to
    /// scroll (nothing scrolled off yet, or a full-screen program).
    pub fn scroll_state(&self) -> Option<ScrollBar> {
        let parser = self.lock();
        let grid = parser.grid();
        if grid.is_alt() || grid.scrollback_len() == 0 {
            return None;
        }
        let mut view = self.view.borrow_mut();
        view.sync(grid);
        Some(ScrollBar {
            history: grid.scrollback_len(),
            offset: view.offset(),
        })
    }

    /// Scroll to `offset` lines back (0 is the live screen) and show the bar.
    pub fn scroll_to(&self, offset: usize) {
        self.show_bar();
        let parser = self.lock();
        self.view.borrow_mut().set_offset(offset, parser.grid());
    }

    /// Show the scroll bar for a while.
    pub fn show_bar(&self) {
        self.wheel_at.set(Some(Instant::now()));
    }

    /// Scroll the history: positive `lines` go towards older output.
    pub fn scroll_lines(&self, lines: i32) {
        self.wheel_at.set(Some(Instant::now()));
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
    writer: PtyWriter,
    proxy: EventLoopProxy<UserEvent>,
) {
    let mut buffer = [0u8; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                let replies = {
                    let mut parser = parser
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    parser.feed(&buffer[..read]);
                    parser.take_replies()
                };
                // Answer the child's queries (cursor position, device
                // attributes) without holding the parser lock.
                if !replies.is_empty() {
                    if let Err(err) = writer.write_all(&replies) {
                        eprintln!("myterm: failed to answer the child: {err}");
                    }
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
