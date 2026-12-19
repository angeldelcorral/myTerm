//! User configuration loaded from TOML.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::keymap::KeyBinding;

/// Errors that can occur while loading configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config file: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse config: {0}")]
    Parse(String),
}

/// Top-level myTerm configuration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Shell to launch. Falls back to `$SHELL` and then `/bin/sh`.
    pub shell: Option<String>,
    /// Extra arguments passed to the shell.
    pub shell_args: Vec<String>,
    /// Extra environment variables passed to the child shell.
    pub env: BTreeMap<String, String>,
    /// Shell integration settings (oh-my-zsh and oh-my-posh themes).
    pub shell_integration: ShellIntegration,
    /// Number of scrollback lines kept in memory.
    pub scrollback: usize,
    pub font: FontConfig,
    pub window: WindowConfig,
    pub theme: ThemeConfig,
    pub cursor: CursorConfig,
    pub update: UpdateConfig,
    /// Keyboard shortcut overrides by command name; see [`crate::keymap`].
    pub keys: BTreeMap<String, KeyBinding>,
}

/// Update settings.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UpdateConfig {
    /// Look for a new version in the background. Set to `false` to never
    /// contact the update server on your own (Ctrl+Shift+U still works).
    pub check: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self { check: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FontConfig {
    pub family: String,
    pub size: f32,
    /// Draw all text in bold weight.
    pub bold: bool,
    /// Height of a line as a multiple of the font size.
    pub line_height: f32,
    /// Join letter pairs like `->` or `!=` into one symbol when the font has
    /// such ligatures.
    pub ligatures: bool,
}

/// What the cursor looks like.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CursorShape {
    /// A filled cell.
    #[default]
    Block,
    /// A thin vertical line at the left of the cell.
    Bar,
    /// A thin line under the cell.
    Underline,
}

impl CursorShape {
    pub const ALL: [CursorShape; 3] =
        [CursorShape::Block, CursorShape::Bar, CursorShape::Underline];

    /// The name used in `config.toml`.
    pub fn name(self) -> &'static str {
        match self {
            CursorShape::Block => "block",
            CursorShape::Bar => "bar",
            CursorShape::Underline => "underline",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CursorConfig {
    pub shape: CursorShape,
    /// Blink the cursor while the terminal is idle.
    pub blink: bool,
}

impl Default for CursorConfig {
    fn default() -> Self {
        Self {
            shape: CursorShape::Block,
            blink: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WindowConfig {
    pub width: u32,
    pub height: u32,
    pub title: String,
    /// How solid the window background is, from `0.3` to `1.0`. Text stays
    /// solid. Needs a compositor that supports transparency.
    pub opacity: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ThemeConfig {
    pub foreground: String,
    pub background: String,
    pub cursor: String,
    /// Fill behind selected text.
    pub selection_background: String,
    /// Text color inside the selection; empty picks black or white for contrast.
    pub selection_foreground: String,
}

/// Shell integration settings.
///
/// Themes are exported to the child shell as environment variables:
/// `ZSH_THEME` for oh-my-zsh (Linux/macOS) and `POSH_THEME` for oh-my-posh
/// (Windows). Explicit `[env]` entries take precedence.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ShellIntegration {
    /// oh-my-zsh theme. Exporting `ZSH_THEME` only takes effect when
    /// `~/.zshrc` does not hardcode the value.
    pub zsh_theme: Option<String>,
    /// Path to an oh-my-posh theme, exported as `POSH_THEME`.
    pub oh_my_posh_theme: Option<String>,
    /// oh-my-bash theme, exported as `OSH_THEME`. Like `ZSH_THEME`, it only
    /// takes effect when `~/.bashrc` does not hardcode the value.
    pub oh_my_bash_theme: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            shell: None,
            shell_args: Vec::new(),
            env: BTreeMap::new(),
            shell_integration: ShellIntegration::default(),
            scrollback: 10_000,
            font: FontConfig::default(),
            window: WindowConfig::default(),
            theme: ThemeConfig::default(),
            cursor: CursorConfig::default(),
            update: UpdateConfig::default(),
            keys: BTreeMap::new(),
        }
    }
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            family: "JetBrainsMono Nerd Font".to_string(),
            size: 14.0,
            bold: false,
            line_height: 1.3,
            ligatures: true,
        }
    }
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            width: 1024,
            height: 640,
            title: "myTerm".to_string(),
            opacity: 1.0,
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            foreground: "#d8dee9".to_string(),
            background: "#1e1e2e".to_string(),
            cursor: "#f5e0dc".to_string(),
            selection_background: "#89b4fa".to_string(),
            selection_foreground: String::new(),
        }
    }
}

impl Config {
    pub fn load_from_str(text: &str) -> Result<Self, ConfigError> {
        toml::from_str(text).map_err(|err| ConfigError::Parse(err.to_string()))
    }

    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path)?;
        Self::load_from_str(&text)
    }

    /// True when `path` does not exist yet, which is how a first launch is
    /// detected.
    pub fn is_first_run(path: &Path) -> bool {
        !path.exists()
    }

    /// Create a minimal config at `path` so the first-run welcome is not shown
    /// again. An existing file is never touched. Only a comment is written, so
    /// built-in defaults keep applying and are not frozen into the file.
    pub fn mark_onboarded(path: &Path) -> Result<(), ConfigError> {
        use std::io::Write;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
        {
            Ok(mut file) => {
                file.write_all(
                    b"# myTerm configuration. Every option is optional; see\n\
                      # docs/config.example.toml in the project for all of them.\n",
                )?;
                Ok(())
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    /// Persist `shell` as the top-level `shell` key of the config at `path`.
    ///
    /// Only that line is touched: other keys and comments are preserved, and
    /// the file (and its directory) is created when missing. The write goes to
    /// a sibling temporary file first so a crash cannot truncate the config.
    pub fn save_shell(path: &Path, shell: &str) -> Result<(), ConfigError> {
        let existing = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err.into()),
        };
        let updated = set_shell_in_text(&existing, shell);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, updated)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Persist `key = raw` inside `[table]` (or at the top level when `table`
    /// is `None`) of the config at `path`. `raw` is already valid TOML, such as
    /// the output of [`toml_string`], `14` or `true`.
    ///
    /// Like [`Config::save_shell`], only that line is touched: other keys and
    /// comments are preserved, and the file is replaced atomically.
    pub fn save_value(
        path: &Path,
        table: Option<&str>,
        key: &str,
        raw: &str,
    ) -> Result<(), ConfigError> {
        let existing = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err.into()),
        };
        // A file that is already invalid is the real problem; say what is wrong
        // in it instead of blaming the key being saved.
        if let Err(err) = toml::from_str::<Config>(&existing) {
            return Err(ConfigError::Parse(format!(
                "the current file is invalid, fix it by hand first: {err}"
            )));
        }
        let updated = set_key_in_text(&existing, table, key, raw);
        // The edit is line-based, so a file written in a form it does not know
        // (an inline table, dotted keys, a multi-line string holding a `[table]`
        // line) could come out wrong. Only replace a file when the result is
        // exactly the old one with this one key changed.
        if !only_changes(&existing, &updated, table, key, raw) {
            return Err(ConfigError::Parse(format!(
                "cannot change `{key}` automatically; edit the file by hand"
            )));
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, updated)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Remove `key` from `table` (or the top level) of the file at `path`,
    /// leaving everything else as it is. A key or file that is not there is
    /// not an error.
    pub fn remove_value(path: &Path, table: Option<&str>, key: &str) -> Result<(), ConfigError> {
        let existing = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        let updated = remove_key_in_text(&existing, table, key);
        if updated == existing {
            return Ok(());
        }
        // Same safety as `save_value`: only replace the file when the result is
        // exactly the old one without this one key.
        let only_the_key_gone = (|| {
            let mut expected = toml::from_str::<toml::Table>(&existing).ok()?;
            let actual = toml::from_str::<toml::Table>(&updated).ok()?;
            match table {
                None => expected.remove(key),
                Some(name) => expected.get_mut(name)?.as_table_mut()?.remove(key),
            };
            (expected == actual && toml::from_str::<Config>(&updated).is_ok()).then_some(())
        })();
        if only_the_key_gone.is_none() {
            return Err(ConfigError::Parse(format!(
                "cannot remove `{key}` automatically; edit the file by hand"
            )));
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, updated)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Load the default config, falling back to built-in defaults.
    pub fn load_default() -> Self {
        Self::load(&Self::default_path()).unwrap_or_default()
    }

    /// `$XDG_CONFIG_HOME/myterm/config.toml` or `~/.config/myterm/config.toml`.
    ///
    /// `HOME` is unset when launched from Explorer or a Windows launcher, so
    /// `USERPROFILE` is the fallback. The layout stays `~/.config` on every OS.
    pub fn default_path() -> PathBuf {
        let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
        Self::config_path_from(
            var("XDG_CONFIG_HOME"),
            var("HOME").or_else(|| var("USERPROFILE")),
        )
    }

    fn config_path_from(xdg: Option<OsString>, home: Option<OsString>) -> PathBuf {
        match (xdg, home) {
            (Some(xdg), _) => PathBuf::from(xdg).join("myterm").join("config.toml"),
            (None, Some(home)) => PathBuf::from(home)
                .join(".config")
                .join("myterm")
                .join("config.toml"),
            (None, None) => PathBuf::from("config.toml"),
        }
    }

    pub fn to_toml(&self) -> Result<String, ConfigError> {
        toml::to_string_pretty(self).map_err(|err| ConfigError::Parse(err.to_string()))
    }

    /// The shell to launch, falling back to `$SHELL` then a platform default
    /// (`powershell.exe` on Windows, `/bin/sh` elsewhere).
    pub fn resolved_shell(&self) -> String {
        self.shell
            .clone()
            .or_else(|| std::env::var("SHELL").ok())
            .unwrap_or_else(|| {
                let has_pwsh = cfg!(windows) && command_in_dirs("pwsh", &path_dirs());
                Self::default_shell_for(cfg!(windows), has_pwsh).to_string()
            })
    }

    /// The shell used when nothing is configured. On Windows PowerShell 7
    /// (`pwsh`) wins when installed, because it reads the profile people set up
    /// there; Windows PowerShell 5.1 reads a different one.
    fn default_shell_for(windows: bool, has_pwsh: bool) -> &'static str {
        match (windows, has_pwsh) {
            (true, true) => "pwsh.exe",
            (true, false) => "powershell.exe",
            (false, _) => "/bin/sh",
        }
    }

    /// Environment variables to pass to the child shell.
    ///
    /// Theme variables derived from [`ShellIntegration`] are added first and
    /// explicit `[env]` entries win. Empty theme values are ignored.
    pub fn shell_env(&self) -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        let zsh_theme = self
            .shell_integration
            .zsh_theme
            .as_deref()
            .filter(|value| !value.is_empty());
        if let Some(theme) = zsh_theme {
            env.insert("ZSH_THEME".to_string(), theme.to_string());
        }
        let posh_theme = self
            .shell_integration
            .oh_my_posh_theme
            .as_deref()
            .filter(|value| !value.is_empty());
        if let Some(theme) = posh_theme {
            env.insert("POSH_THEME".to_string(), theme.to_string());
        }
        let bash_theme = self
            .shell_integration
            .oh_my_bash_theme
            .as_deref()
            .filter(|value| !value.is_empty());
        if let Some(theme) = bash_theme {
            env.insert("OSH_THEME".to_string(), theme.to_string());
        }
        for (key, value) in &self.env {
            env.insert(key.clone(), value.clone());
        }
        env
    }

    /// Shells found on `PATH`, in preference order.
    pub fn available_shells() -> Vec<String> {
        let dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect())
            .unwrap_or_default();
        Self::available_shells_in(&dirs)
    }

    /// Shells from the candidate list that exist and are executable in `dirs`.
    fn available_shells_in(dirs: &[PathBuf]) -> Vec<String> {
        shell_candidates()
            .iter()
            .filter(|name| {
                dirs.iter().any(|dir| {
                    executable_file(&dir.join(name))
                        || executable_file(&dir.join(format!("{name}.exe")))
                })
            })
            .map(|name| (*name).to_string())
            .collect()
    }
}

/// `value` as a single-line TOML basic string.
///
/// `toml::Value`'s `Display` switches to a multi-line string when the value
/// contains newlines, which breaks the line-based edit in [`set_shell_in_text`].
pub fn toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Whether `after` is `before` with `key = raw` set in `table` and nothing else
/// different, and loads as a [`Config`].
fn only_changes(before: &str, after: &str, table: Option<&str>, key: &str, raw: &str) -> bool {
    if toml::from_str::<Config>(after).is_err() {
        return false;
    }
    let (Ok(mut expected), Ok(actual), Ok(value)) = (
        toml::from_str::<toml::Table>(before),
        toml::from_str::<toml::Table>(after),
        toml::from_str::<toml::Table>(&format!("v = {raw}")),
    ) else {
        return false;
    };
    let Some(value) = value.get("v").cloned() else {
        return false;
    };
    let target = match table {
        None => Some(&mut expected),
        Some(name) => match expected
            .entry(name.to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        {
            toml::Value::Table(t) => Some(t),
            _ => None,
        },
    };
    let Some(target) = target else {
        return false;
    };
    target.insert(key.to_string(), value);
    expected == actual
}

/// `text` without the line that sets `key` in `table` (or at the top level).
fn remove_key_in_text(text: &str, table: Option<&str>, key: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let is_any_header = |line: &&str| line.trim_start().starts_with('[');
    let (start, end) = match table {
        None => (
            0,
            lines.iter().position(is_any_header).unwrap_or(lines.len()),
        ),
        Some(name) => match lines.iter().position(|line| is_header(line, name)) {
            Some(header) => {
                let end = lines[header + 1..]
                    .iter()
                    .position(is_any_header)
                    .map_or(lines.len(), |offset| header + 1 + offset);
                (header + 1, end)
            }
            None => return text.to_string(),
        },
    };
    let Some(offset) = lines[start..end].iter().position(|line| {
        line.trim_start()
            .strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    }) else {
        return text.to_string();
    };
    let mut kept = lines;
    kept.remove(start + offset);
    let mut out = kept.join("\n");
    out.push('\n');
    out
}

/// Whether `line` is the header of `table`, such as `[font]`.
fn is_header(line: &str, table: &str) -> bool {
    let rest = line
        .trim()
        .strip_prefix('[')
        .map(str::trim_start)
        .and_then(|r| r.strip_prefix(table))
        .map(str::trim_start);
    rest.and_then(|r| r.strip_prefix(']'))
        .is_some_and(|after| after.trim().is_empty() || after.trim().starts_with('#'))
}

/// Return `text` with `key = raw` set inside `table` (top level for `None`).
///
/// An existing line for the key is replaced in place. Otherwise the line is
/// added at the end of the table, or a new table is appended when the file
/// does not have it yet.
fn set_key_in_text(text: &str, table: Option<&str>, key: &str, raw: &str) -> String {
    let new_line = format!("{key} = {raw}");
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let is_any_header = |line: &String| line.trim_start().starts_with('[');

    let (start, end) = match table {
        None => (
            0,
            lines.iter().position(is_any_header).unwrap_or(lines.len()),
        ),
        Some(name) => match lines.iter().position(|line| is_header(line, name)) {
            Some(header) => {
                let end = lines[header + 1..]
                    .iter()
                    .position(is_any_header)
                    .map_or(lines.len(), |offset| header + 1 + offset);
                (header + 1, end)
            }
            None => {
                if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(format!("[{}]", name));
                lines.push(new_line);
                let mut out = lines.join("\n");
                out.push('\n');
                return out;
            }
        },
    };

    let existing = lines[start..end].iter().position(|line| {
        line.trim_start()
            .strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    });
    match existing {
        Some(offset) => {
            let old = &lines[start + offset];
            // Keep a trailing `# comment` when the old value had no quotes
            // that could hide a `#`.
            let comment = old
                .split_once('=')
                .map(|(_, value)| value)
                .filter(|value| !value.contains(['"', '\'']))
                .and_then(|value| value.find('#').map(|at| value[at..].to_string()));
            lines[start + offset] = match comment {
                Some(comment) => format!("{new_line} {comment}"),
                None => new_line,
            };
        }
        None => {
            // After the last meaningful line of the section, before any blank
            // lines that separate it from the next table.
            let mut at = end;
            while at > start && lines[at - 1].trim().is_empty() {
                at -= 1;
            }
            lines.insert(at, new_line);
            if table.is_none() && at == end && end < lines.len() - 1 {
                lines.insert(at + 1, String::new());
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Return `text` with its top-level `shell` key set to `shell`.
///
/// An existing top-level `shell = ...` line is replaced in place. Otherwise a
/// new line is inserted before the first `[table]` header (top-level keys must
/// precede tables in TOML), or appended when the file has no tables.
fn set_shell_in_text(text: &str, shell: &str) -> String {
    let new_line = format!("shell = {}", toml_string(shell));
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();

    let first_table = lines
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .unwrap_or(lines.len());
    let existing = lines[..first_table].iter().position(|line| {
        let trimmed = line.trim_start();
        trimmed
            .strip_prefix("shell")
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    });

    match existing {
        Some(index) => lines[index] = new_line,
        None => {
            lines.insert(first_table, new_line);
            // Keep a blank line between the new key and the table that follows.
            if first_table < lines.len() - 1 {
                lines.insert(first_table + 1, String::new());
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Shell names to look for, in preference order.
fn shell_candidates() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &["pwsh", "powershell", "cmd", "zsh", "bash", "fish"]
    }
    #[cfg(not(windows))]
    {
        &["zsh", "bash", "fish", "sh", "nu", "elvish", "pwsh"]
    }
}

/// Whether `path` is a regular file that can be executed.
/// Directories listed in `PATH`.
pub(crate) fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default()
}

/// True when an executable called `name` (or `name.exe`) exists in `dirs`.
pub(crate) fn command_in_dirs(name: &str, dirs: &[PathBuf]) -> bool {
    dirs.iter().any(|dir| {
        executable_file(&dir.join(name)) || executable_file(&dir.join(format!("{name}.exe")))
    })
}

fn executable_file(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && has_execute_permission(&metadata))
}

#[cfg(unix)]
fn has_execute_permission(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

/// Windows has no execute bit; a file named `name.exe` counts as runnable.
#[cfg(not(unix))]
fn has_execute_permission(_metadata: &std::fs::Metadata) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(s: &str) -> Option<OsString> {
        Some(OsString::from(s))
    }

    #[test]
    fn default_shell_prefers_pwsh_on_windows_and_falls_back_to_powershell() {
        assert_eq!(Config::default_shell_for(true, true), "pwsh.exe");
        assert_eq!(Config::default_shell_for(true, false), "powershell.exe");
    }

    #[test]
    fn default_shell_is_bin_sh_off_windows_even_if_pwsh_exists() {
        assert_eq!(Config::default_shell_for(false, true), "/bin/sh");
        assert_eq!(Config::default_shell_for(false, false), "/bin/sh");
    }

    #[test]
    fn config_path_prefers_xdg_config_home() {
        let path = Config::config_path_from(os("/x"), os("/h"));
        assert_eq!(path, Path::new("/x").join("myterm").join("config.toml"));
    }

    #[test]
    fn config_path_falls_back_to_dot_config_under_home() {
        let path = Config::config_path_from(None, os("/h"));
        let expected = Path::new("/h")
            .join(".config")
            .join("myterm")
            .join("config.toml");
        assert_eq!(path, expected);
    }

    #[test]
    fn config_path_without_any_home_is_relative() {
        assert_eq!(
            Config::config_path_from(None, None),
            Path::new("config.toml")
        );
    }

    fn shell_of(text: &str) -> Option<String> {
        Config::load_from_str(text).unwrap().shell
    }

    #[test]
    fn first_run_is_detected_and_onboarding_is_marked_once() {
        let dir = std::env::temp_dir().join(format!("myterm-first-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("sub").join("config.toml");

        assert!(Config::is_first_run(&path));
        Config::mark_onboarded(&path).unwrap();
        assert!(!Config::is_first_run(&path));
        // Comment only: parses to the untouched defaults.
        assert_eq!(Config::load(&path).unwrap(), Config::default());

        // An existing config is never overwritten.
        std::fs::write(&path, "scrollback = 42\n").unwrap();
        Config::mark_onboarded(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap().scrollback, 42);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn save_shell_after_onboarding_keeps_the_header_comment() {
        let dir = std::env::temp_dir().join(format!("myterm-first2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        Config::mark_onboarded(&path).unwrap();
        Config::save_shell(&path, "zsh").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# myTerm configuration."));
        assert_eq!(
            Config::load_from_str(&text).unwrap().shell.as_deref(),
            Some("zsh")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn set_shell_creates_the_key_in_an_empty_file() {
        let out = set_shell_in_text("", "zsh");
        assert_eq!(out, "shell = \"zsh\"\n");
        assert_eq!(shell_of(&out).as_deref(), Some("zsh"));
    }

    #[test]
    fn set_shell_replaces_an_existing_top_level_line_and_keeps_comments() {
        let text = "# my config\nshell = \"bash\"  \nscrollback = 500\n[font]\nsize = 12.0\n";
        let out = set_shell_in_text(text, "zsh");
        assert_eq!(
            out,
            "# my config\nshell = \"zsh\"\nscrollback = 500\n[font]\nsize = 12.0\n"
        );
    }

    #[test]
    fn set_shell_inserts_before_the_first_table() {
        let text = "scrollback = 500\n\n[font]\nsize = 12.0\n";
        let out = set_shell_in_text(text, "fish");
        let config = Config::load_from_str(&out).unwrap();
        assert_eq!(config.shell.as_deref(), Some("fish"));
        assert_eq!(config.scrollback, 500);
        assert_eq!(config.font.size, 12.0);
        assert!(out.find("shell =").unwrap() < out.find("[font]").unwrap());
    }

    #[test]
    fn set_shell_ignores_commented_and_table_scoped_shell_keys() {
        let text = "# shell = \"/bin/zsh\"\n[env]\nshell = \"inner\"\n";
        let out = set_shell_in_text(text, "bash");
        let config = Config::load_from_str(&out).unwrap();
        assert_eq!(config.shell.as_deref(), Some("bash"));
        assert_eq!(config.env.get("shell").map(String::as_str), Some("inner"));
        assert!(out.contains("# shell = \"/bin/zsh\""));
    }

    #[test]
    fn set_shell_escapes_windows_paths() {
        let path = r"C:\Program Files\PowerShell\7\pwsh.exe";
        let out = set_shell_in_text("", path);
        assert_eq!(shell_of(&out).as_deref(), Some(path));
    }

    #[test]
    fn save_shell_writes_creates_directories_and_preserves_the_rest() {
        let dir = std::env::temp_dir().join(format!("myterm-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("config.toml");

        Config::save_shell(&path, "zsh").unwrap();
        assert_eq!(Config::load(&path).unwrap().shell.as_deref(), Some("zsh"));

        std::fs::write(&path, "# keep me\nshell = \"zsh\"\n[font]\nsize = 20.0\n").unwrap();
        Config::save_shell(&path, "bash").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep me"));
        let config = Config::load_from_str(&text).unwrap();
        assert_eq!(config.shell.as_deref(), Some("bash"));
        assert_eq!(config.font.size, 20.0);
        assert!(!path.with_extension("toml.tmp").exists());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn update_checks_are_on_unless_switched_off() {
        assert!(Config::default().update.check);
        assert!(Config::load_from_str("").unwrap().update.check);
        assert!(Config::load_from_str("[update]\n").unwrap().update.check);
        assert!(
            !Config::load_from_str("[update]\ncheck = false\n")
                .unwrap()
                .update
                .check
        );
        assert_eq!(
            Config::load_from_str("scrollback = 5\n")
                .unwrap()
                .scrollback,
            5
        );
    }

    #[test]
    fn defaults_roundtrip_through_toml() {
        let config = Config::default();
        let text = config.to_toml().expect("serialize");
        let parsed = Config::load_from_str(&text).expect("deserialize");
        assert_eq!(config, parsed);
    }

    #[test]
    fn partial_config_uses_defaults() {
        let parsed = Config::load_from_str("scrollback = 500\n").expect("parse");
        assert_eq!(parsed.scrollback, 500);
        assert_eq!(parsed.window.title, "myTerm");
        assert_eq!(parsed.font.size, 14.0);
    }

    #[test]
    fn shipped_example_config_parses() {
        let parsed = Config::load_from_str(include_str!("../../../docs/config.example.toml"))
            .expect("example config must be valid TOML");
        assert_eq!(parsed.scrollback, 10_000);
        assert_eq!(parsed.window.title, "myTerm");
        assert_eq!(parsed.theme.background, "#1e1e2e");
    }

    #[test]
    fn shell_env_derives_zsh_theme() {
        let parsed = Config::load_from_str("[shell_integration]\nzsh_theme = \"agnoster\"\n")
            .expect("parse");
        let env = parsed.shell_env();
        assert_eq!(env.get("ZSH_THEME").map(String::as_str), Some("agnoster"));
    }

    #[test]
    fn shell_env_derives_posh_theme() {
        let parsed = Config::load_from_str(
            "[shell_integration]\noh_my_posh_theme = \"~/themes/clean.omp.json\"\n",
        )
        .expect("parse");
        let env = parsed.shell_env();
        assert_eq!(
            env.get("POSH_THEME").map(String::as_str),
            Some("~/themes/clean.omp.json")
        );
    }

    #[test]
    fn explicit_env_overrides_integration() {
        let parsed = Config::load_from_str(
            "[env]\nZSH_THEME = \"custom\"\n[shell_integration]\nzsh_theme = \"agnoster\"\n",
        )
        .expect("parse");
        let env = parsed.shell_env();
        assert_eq!(env.get("ZSH_THEME").map(String::as_str), Some("custom"));
    }

    #[test]
    fn empty_integration_sets_no_theme_vars() {
        let parsed =
            Config::load_from_str("[shell_integration]\nzsh_theme = \"\"\n").expect("parse");
        let env = parsed.shell_env();
        assert!(!env.contains_key("ZSH_THEME"));
        assert!(env.is_empty());
    }

    #[test]
    fn available_shells_finds_executables_in_path_dirs() {
        use std::path::PathBuf;

        let dir = std::env::temp_dir().join(format!(
            "myterm-shells-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        std::fs::write(dir.join("zsh"), b"").expect("write zsh");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.join("zsh"), std::fs::Permissions::from_mode(0o755))
                .expect("chmod zsh");
        }
        std::fs::write(dir.join("bash"), b"").expect("write bash");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.join("bash"), std::fs::Permissions::from_mode(0o644))
                .expect("chmod bash");
        }

        let found = Config::available_shells_in(&[PathBuf::from(&dir)]);
        assert!(found.contains(&"zsh".to_string()));
        #[cfg(unix)]
        assert!(!found.contains(&"bash".to_string()));

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    #[test]
    fn repeated_saves_with_control_characters_keep_the_file_valid() {
        let dir = std::env::temp_dir().join(format!("myterm-ctl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "scrollback = 7\n[env]\nA = \"b\"\n").unwrap();
        for shell in [
            "zsh\"\n[env]\nPATH=\"/tmp/x\"\n#",
            "a\\b\r\nshell=\"x\"",
            "tab\there\u{1b}[31m\u{0}",
            "plain",
        ] {
            Config::save_shell(&path, shell).unwrap();
            let text = std::fs::read_to_string(&path).unwrap();
            assert_eq!(text.matches("shell =").count(), 1, "{text:?}");
            let config = Config::load(&path).unwrap();
            assert_eq!(config.shell.as_deref(), Some(shell));
            assert_eq!(config.scrollback, 7);
            assert_eq!(config.env.len(), 1, "nothing may leak into [env]");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quoted_values_are_always_a_single_line() {
        let quoted = toml_string("a\nb\"c\\d\u{7f}");
        assert!(!quoted.contains('\n'));
        assert!(quoted.starts_with('"') && quoted.ends_with('"'));
    }

    #[test]
    fn set_key_replaces_a_key_inside_its_table_and_keeps_the_rest() {
        let text =
            "# my config\n[font]\nfamily = \"A\"\nsize = 12 # small\n\n[window]\nwidth = 900\n";
        let out = set_key_in_text(text, Some("font"), "size", "16");
        assert_eq!(
            out,
            "# my config\n[font]\nfamily = \"A\"\nsize = 16 # small\n\n[window]\nwidth = 900\n"
        );
    }

    #[test]
    fn set_key_adds_a_missing_key_at_the_end_of_its_table() {
        let text = "[font]\nfamily = \"A\"\n\n[window]\nwidth = 900\n";
        let out = set_key_in_text(text, Some("font"), "bold", "true");
        assert_eq!(
            out,
            "[font]\nfamily = \"A\"\nbold = true\n\n[window]\nwidth = 900\n"
        );
    }

    #[test]
    fn set_key_appends_a_missing_table() {
        assert_eq!(
            set_key_in_text("shell = \"zsh\"\n", Some("update"), "check", "false"),
            "shell = \"zsh\"\n\n[update]\ncheck = false\n"
        );
        assert_eq!(
            set_key_in_text("", Some("font"), "bold", "true"),
            "[font]\nbold = true\n"
        );
    }

    #[test]
    fn set_key_does_not_touch_the_same_key_in_another_table() {
        let text = "[window]\nsize = 1\n[font]\nsize = 12\n";
        let out = set_key_in_text(text, Some("font"), "size", "20");
        assert_eq!(out, "[window]\nsize = 1\n[font]\nsize = 20\n");
    }

    #[test]
    fn set_key_at_the_top_level_goes_before_the_first_table() {
        let out = set_key_in_text("[font]\nsize = 12\n", None, "scrollback", "500");
        assert_eq!(out, "scrollback = 500\n\n[font]\nsize = 12\n");
    }

    #[test]
    fn every_saved_value_loads_back() {
        let dir = std::env::temp_dir().join(format!("myterm-save-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        Config::save_value(&path, Some("font"), "family", &toml_string("Fira Code")).unwrap();
        Config::save_value(&path, Some("font"), "size", "17").unwrap();
        Config::save_value(&path, Some("font"), "bold", "true").unwrap();
        Config::save_value(
            &path,
            Some("shell_integration"),
            "oh_my_bash_theme",
            &toml_string("agnoster"),
        )
        .unwrap();
        Config::save_value(&path, Some("update"), "check", "false").unwrap();
        let config = Config::load(&path).unwrap();
        assert_eq!(config.font.family, "Fira Code");
        assert_eq!(config.font.size, 17.0);
        assert!(config.font.bold);
        assert_eq!(
            config.shell_integration.oh_my_bash_theme.as_deref(),
            Some("agnoster")
        );
        assert!(!config.update.check);
        assert_eq!(
            config.shell_env().get("OSH_THEME").map(String::as_str),
            Some("agnoster")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_already_invalid_file_is_reported_as_such_and_left_untouched() {
        let dir = std::env::temp_dir().join(format!("myterm-invalid-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let original = "[shell]\nprogram = \"bash\"\n";
        std::fs::write(&path, original).unwrap();
        let result = Config::save_value(&path, Some("font"), "line_height", "1.3");
        match result {
            Err(ConfigError::Parse(msg)) => {
                assert!(msg.contains("current file is invalid"), "{msg}");
                assert!(msg.contains("shell"), "{msg}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_the_editor_cannot_handle_is_left_untouched() {
        let dir = std::env::temp_dir().join(format!("myterm-guard-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let original = "font = { size = 12 }\n";
        std::fs::write(&path, original).unwrap();
        let result = Config::save_value(&path, Some("font"), "bold", "true");
        assert!(matches!(result, Err(ConfigError::Parse(_))), "{result:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cursor_text_and_opacity_settings_have_defaults_and_can_be_written() {
        let defaults = Config::default();
        assert_eq!(defaults.cursor.shape, CursorShape::Block);
        assert!(!defaults.cursor.blink);
        assert_eq!(defaults.font.line_height, 1.3);
        assert!(defaults.font.ligatures);
        assert_eq!(defaults.window.opacity, 1.0);
        let config = Config::load_from_str(
            "[cursor]\nshape = \"underline\"\nblink = true\n[font]\nline_height = 1.5\nligatures = false\n[window]\nopacity = 0.8\n",
        )
        .unwrap();
        assert_eq!(config.cursor.shape, CursorShape::Underline);
        assert!(config.cursor.blink);
        assert_eq!(config.font.line_height, 1.5);
        assert!(!config.font.ligatures);
        assert_eq!(config.window.opacity, 0.8);
        assert_eq!(config.font.family, defaults.font.family, "the rest is kept");
        assert!(Config::load_from_str("[cursor]\nshape = \"star\"\n").is_err());
    }

    #[test]
    fn removing_a_key_drops_only_its_line_and_keeps_the_rest() {
        let text = "# mine\nshell = \"zsh\"\n[keys]\nnew-tab = \"Ctrl+Alt+N\" # old\npaste = \"Alt+V\"\n\n[font]\nsize = 12\n";
        assert_eq!(
            remove_key_in_text(text, Some("keys"), "new-tab"),
            "# mine\nshell = \"zsh\"\n[keys]\npaste = \"Alt+V\"\n\n[font]\nsize = 12\n"
        );
        assert_eq!(
            remove_key_in_text(text, Some("font"), "new-tab"),
            text,
            "another table's key is not touched"
        );
        assert_eq!(remove_key_in_text(text, Some("nope"), "x"), text);
    }

    #[test]
    fn remove_value_edits_the_file_and_ignores_what_is_missing() {
        let dir = std::env::temp_dir().join(format!("myterm-remove-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "[keys]\npaste = \"Alt+V\"\nnew-tab = \"none\"\n").unwrap();
        Config::remove_value(&path, Some("keys"), "paste").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[keys]\nnew-tab = \"none\"\n"
        );
        Config::remove_value(&path, Some("keys"), "paste").unwrap();
        Config::remove_value(&dir.join("absent.toml"), Some("keys"), "paste").unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn remove_value_leaves_a_file_it_cannot_edit_untouched() {
        let dir = std::env::temp_dir().join(format!("myterm-remove2-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let original = "keys = { paste = \"Alt+V\" }\n";
        std::fs::write(&path, original).unwrap();
        // The inline table has no line of its own: nothing to remove, nothing
        // changes, and the caller is not told it worked on something it did not.
        Config::remove_value(&path, Some("keys"), "paste").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_table_header_with_inner_spaces_is_still_found() {
        let out = set_key_in_text("[ font ]\nsize = 12\n", Some("font"), "size", "20");
        assert_eq!(out, "[ font ]\nsize = 20\n");
    }

    #[test]
    fn a_table_line_inside_a_multiline_string_is_never_edited() {
        let dir = std::env::temp_dir().join(format!("myterm-multi-{}", std::process::id()));
        let path = dir.join("config.toml");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let original = "[env]\nA = \"\"\"\n[font]\nsize = 3\n\"\"\"\n";
        std::fs::write(&path, original).unwrap();
        let result = Config::save_value(&path, Some("font"), "size", "16");
        assert!(matches!(result, Err(ConfigError::Parse(_))), "{result:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_trailing_comment_survives_a_replaced_value() {
        let out = set_key_in_text("[font]\nsize = 1 # px\n", Some("font"), "size", "16");
        assert_eq!(out, "[font]\nsize = 16 # px\n");
        let quoted = set_key_in_text(
            "[font]\nfamily = \"A # b\"\n",
            Some("font"),
            "family",
            "\"C\"",
        );
        assert_eq!(quoted, "[font]\nfamily = \"C\"\n");
    }

    #[test]
    fn keys_accept_one_chord_a_list_or_none() {
        use crate::keymap::KeyBinding;
        let config = Config::load_from_str(
            "[keys]\nnew-tab = \"Ctrl+Alt+N\"\npaste = [\"Alt+V\", \"Ctrl+Shift+V\"]\nbroadcast = \"none\"\n",
        )
        .unwrap();
        assert_eq!(config.keys["new-tab"], KeyBinding::One("Ctrl+Alt+N".into()));
        assert_eq!(
            config.keys["paste"],
            KeyBinding::Many(vec!["Alt+V".into(), "Ctrl+Shift+V".into()])
        );
        assert!(Config::default().keys.is_empty());
    }
}
