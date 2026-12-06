//! User configuration loaded from TOML.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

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
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FontConfig {
    pub family: String,
    pub size: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WindowConfig {
    pub width: u32,
    pub height: u32,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ThemeConfig {
    pub foreground: String,
    pub background: String,
    pub cursor: String,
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
        }
    }
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            family: "JetBrainsMono Nerd Font".to_string(),
            size: 14.0,
        }
    }
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            width: 1024,
            height: 640,
            title: "myTerm".to_string(),
        }
    }
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            foreground: "#d8dee9".to_string(),
            background: "#1e1e2e".to_string(),
            cursor: "#f5e0dc".to_string(),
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

    /// Load the default config, falling back to built-in defaults.
    pub fn load_default() -> Self {
        Self::load(&Self::default_path()).unwrap_or_default()
    }

    /// `$XDG_CONFIG_HOME/myterm/config.toml` or `~/.config/myterm/config.toml`.
    pub fn default_path() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            PathBuf::from(xdg).join("myterm").join("config.toml")
        } else if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home)
                .join(".config")
                .join("myterm")
                .join("config.toml")
        } else {
            PathBuf::from("config.toml")
        }
    }

    pub fn to_toml(&self) -> Result<String, ConfigError> {
        toml::to_string_pretty(self).map_err(|err| ConfigError::Parse(err.to_string()))
    }

    /// The shell to launch, falling back to `$SHELL` then `/bin/sh`.
    pub fn resolved_shell(&self) -> String {
        self.shell
            .clone()
            .or_else(|| std::env::var("SHELL").ok())
            .unwrap_or_else(|| "/bin/sh".to_string())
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
fn executable_file(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
