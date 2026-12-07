//! Pseudo-terminal sessions built on `portable-pty` (Unix PTY + Windows ConPTY).

use std::collections::BTreeMap;
use std::io::{Read, Write};

use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use thiserror::Error;

/// The child's output stream, decoupled from the session so it can be read on
/// a dedicated thread.
pub type PtyReader = Box<dyn Read + Send>;

/// Errors that can occur while setting up or driving a PTY session.
#[derive(Debug, Error)]
pub enum PtyError {
    #[error("failed to open pty: {0}")]
    Open(String),
    #[error("failed to spawn command: {0}")]
    Spawn(String),
    #[error("failed to obtain pty reader: {0}")]
    Reader(String),
    #[error("failed to obtain pty writer: {0}")]
    Writer(String),
    #[error("pty resize failed: {0}")]
    Resize(String),
    #[error("failed to signal child: {0}")]
    Signal(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Environment variables set on the child: terminal identification plus the
/// caller's own entries.
///
/// The child must see myTerm's capabilities, not those of whatever launched
/// it: a desktop launcher passes no `TERM`, which shells then treat as
/// `dumb`, and a parent terminal's `TERM` would describe the wrong emulator.
/// Entries in `user` (the config's `[env]`) override these defaults.
fn child_env(user: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    // Windows consoles identify themselves differently; leave them untouched.
    if cfg!(unix) {
        env.insert("TERM".to_string(), "xterm-256color".to_string());
        env.insert("COLORTERM".to_string(), "truecolor".to_string());
    }
    env.extend(user.iter().map(|(k, v)| (k.clone(), v.clone())));
    env
}

/// An interactive PTY session running a child process.
pub struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    cols: u16,
    rows: u16,
}

impl PtySession {
    /// Spawn `shell` with `args` inside a fresh PTY of the given size.
    ///
    /// `env` entries are added on top of the inherited environment, so a
    /// per-profile `ZSH_THEME` or `POSH_THEME` reaches the child shell.
    ///
    /// Returns the session (for writing and resizing) plus a reader that can be
    /// moved to a background thread to stream the child's output.
    pub fn spawn(
        shell: &str,
        args: &[String],
        cols: u16,
        rows: u16,
        env: &BTreeMap<String, String>,
    ) -> Result<(Self, PtyReader), PtyError> {
        let system = native_pty_system();
        let pair = system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| PtyError::Open(err.to_string()))?;

        let mut command = CommandBuilder::new(shell);
        for arg in args {
            command.arg(arg);
        }
        for (key, value) in child_env(env) {
            command.env(key, value);
        }

        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|err| PtyError::Spawn(err.to_string()))?;
        drop(pair.slave);

        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|err| PtyError::Reader(err.to_string()))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|err| PtyError::Writer(err.to_string()))?;

        Ok((
            Self {
                master: pair.master,
                writer,
                child,
                cols,
                rows,
            },
            reader,
        ))
    }

    /// Write input to the child.
    pub fn write_all(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.writer.write_all(data)?;
        self.writer.flush()
    }

    /// Resize the PTY, notifying the child via SIGWINCH (Unix) or ConPTY (Windows).
    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<(), PtyError> {
        self.master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|err| PtyError::Resize(err.to_string()))?;
        self.cols = cols;
        self.rows = rows;
        Ok(())
    }

    pub fn cols(&self) -> u16 {
        self.cols
    }

    pub fn rows(&self) -> u16 {
        self.rows
    }

    /// The child's process id, when the platform exposes one.
    pub fn process_id(&self) -> Option<u32> {
        self.child.process_id()
    }

    /// Non-blocking check for child exit.
    pub fn try_wait(&mut self) -> Option<portable_pty::ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// Terminate the child process.
    pub fn kill(&mut self) -> Result<(), PtyError> {
        self.child
            .kill()
            .map_err(|err| PtyError::Signal(err.to_string()))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn child_receives_environment() {
        let path = std::env::temp_dir().join(format!(
            "myterm-env-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        let mut env = BTreeMap::new();
        env.insert("ZSH_THEME".to_string(), "agnoster".to_string());

        let (mut session, _reader) = PtySession::spawn(
            "/bin/sh",
            &[
                "-c".to_string(),
                format!("printf '%s' \"$ZSH_THEME\" > '{}'", path.display()),
            ],
            80,
            24,
            &env,
        )
        .expect("spawn");

        for _ in 0..200 {
            if session.try_wait().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        let written = std::fs::read_to_string(&path).expect("child wrote the file");
        let _ = std::fs::remove_file(&path);
        assert_eq!(written, "agnoster");
    }

    /// Run `/bin/sh -c 'printf "$TERM $COLORTERM"'` in a PTY and return the output file.
    fn terminal_vars(env: &BTreeMap<String, String>) -> String {
        let path = std::env::temp_dir().join(format!(
            "myterm-term-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        let (mut session, _reader) = PtySession::spawn(
            "/bin/sh",
            &[
                "-c".to_string(),
                format!(
                    "printf '%s %s' \"$TERM\" \"$COLORTERM\" > '{}'",
                    path.display()
                ),
            ],
            80,
            24,
            env,
        )
        .expect("spawn");
        for _ in 0..200 {
            if session.try_wait().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let written = std::fs::read_to_string(&path).expect("child wrote the file");
        let _ = std::fs::remove_file(&path);
        written
    }

    #[test]
    fn child_advertises_xterm_256color_and_truecolor_by_default() {
        assert_eq!(terminal_vars(&BTreeMap::new()), "xterm-256color truecolor");
    }

    #[test]
    fn explicit_env_overrides_the_terminal_defaults() {
        let mut env = BTreeMap::new();
        env.insert("TERM".to_string(), "vt100".to_string());
        env.insert("COLORTERM".to_string(), "24bit".to_string());
        assert_eq!(terminal_vars(&env), "vt100 24bit");
    }

    #[test]
    fn terminal_defaults_apply_when_the_user_sets_nothing() {
        let env = child_env(&BTreeMap::new());
        assert_eq!(env.get("TERM").map(String::as_str), Some("xterm-256color"));
        assert_eq!(env.get("COLORTERM").map(String::as_str), Some("truecolor"));
    }

    #[test]
    fn user_env_wins_over_terminal_defaults_and_is_kept() {
        let mut user = BTreeMap::new();
        user.insert("TERM".to_string(), "vt100".to_string());
        user.insert("ZSH_THEME".to_string(), "agnoster".to_string());
        let env = child_env(&user);
        assert_eq!(env.get("TERM").map(String::as_str), Some("vt100"));
        assert_eq!(env.get("COLORTERM").map(String::as_str), Some("truecolor"));
        assert_eq!(env.get("ZSH_THEME").map(String::as_str), Some("agnoster"));
    }
}
