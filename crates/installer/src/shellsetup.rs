//! What the guided setup does to the user's shell files: back them up, carry
//! aliases and exports over to zsh, and run the chosen commands.
//!
//! Everything here takes the home directory as an argument so it can be tested
//! against a temporary directory and never reads the real one.

use std::io;
use std::path::{Path, PathBuf};

/// Shell startup files a backup keeps, relative to the home directory.
pub const RC_FILES: &[&str] = &[
    ".bashrc",
    ".bash_profile",
    ".profile",
    ".zshrc",
    ".zprofile",
    ".zshenv",
    ".config/fish/config.fish",
];

/// First line of the block appended to `~/.zshrc`; also how a repeat is noticed.
pub const MIGRATION_MARKER: &str = "# --- migrated from ~/.bashrc by the myTerm installer";

/// One command to run in the terminal, shown to the user beforehand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cmd {
    pub label: String,
    pub command: String,
}

/// Everything the user confirmed on the summary screen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Extras {
    /// Name of the backup to create, if any.
    pub backup: Option<String>,
    /// Prerequisites and the framework install, in order.
    pub commands: Vec<Cmd>,
    /// The `ble.sh` file to load from `~/.bashrc` (its install, when needed, is
    /// one of `commands`).
    pub blesh: Option<PathBuf>,
    /// Carry aliases and exports from `~/.bashrc` to `~/.zshrc`.
    pub migrate: bool,
    /// Shell to save as `shell` in myTerm's `config.toml`.
    pub save_shell: Option<String>,
    /// Command that makes the shell the system login shell.
    pub login_shell: Option<Cmd>,
}

impl Extras {
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
            && self.blesh.is_none()
            && !self.migrate
            && self.save_shell.is_none()
            && self.login_shell.is_none()
    }

    /// True when applying this runs commands in the terminal.
    pub fn runs_commands(&self) -> bool {
        !self.commands.is_empty() || self.login_shell.is_some()
    }
}

/// A backup name is a single plain file name: letters, digits, `.`, `_`, `-`.
pub fn valid_backup_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

pub fn default_backup_name(stamp: &str) -> String {
    format!("shell-backup-{stamp}")
}

pub fn backup_dir(home: &Path, name: &str) -> PathBuf {
    home.join(".config")
        .join("myterm")
        .join("backups")
        .join(name)
}

/// Shell startup files that exist today.
pub fn files_to_backup(home: &Path) -> Vec<PathBuf> {
    RC_FILES
        .iter()
        .map(|rel| home.join(rel))
        .filter(|path| path.is_file())
        .collect()
}

/// Copy the existing shell startup files into a new backup directory.
///
/// An existing backup with the same name is never touched.
pub fn backup(home: &Path, name: &str) -> Result<(PathBuf, Vec<String>), String> {
    if !valid_backup_name(name) {
        return Err(format!(
            "`{name}` is not a valid backup name (use letters, digits, `.`, `_` or `-`)"
        ));
    }
    let dir = backup_dir(home, name);
    if dir.exists() {
        return Err(format!(
            "{} already exists; pick another name",
            dir.display()
        ));
    }
    let mut copied = Vec::new();
    for rel in RC_FILES {
        let from = home.join(rel);
        if !from.is_file() {
            continue;
        }
        let to = dir.join(rel);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
        copied.push((*rel).to_string());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok((dir, copied))
}

/// What a migration would carry over and what stays behind.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Migration {
    /// `alias` and `export` lines that work the same in zsh.
    pub kept: Vec<String>,
    /// Other lines (code, comments aside) that stay in `~/.bashrc`.
    pub skipped: usize,
}

/// Exports that only make sense to bash or to oh-my-bash.
fn bash_only(line: &str) -> bool {
    ["PS1", "PROMPT_COMMAND", "HISTCONTROL", "OSH"]
        .iter()
        .any(|name| line.contains(name))
        || line.starts_with("export -f")
}

/// Pick the top-level `alias` and `export` lines of a `.bashrc`.
///
/// Lines inside `if`/`for`/`while`/`case`/function blocks, indented lines and
/// continued lines are left out: copied alone they would lose their context.
pub fn plan_migration(bashrc: &str) -> Migration {
    let mut result = Migration::default();
    let mut depth: i32 = 0;
    for raw in bashrc.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let opens = ["if ", "for ", "while ", "until ", "case ", "select "]
            .iter()
            .any(|kw| trimmed.starts_with(kw))
            || trimmed.ends_with('{');
        let closes = matches!(trimmed, "fi" | "done" | "esac" | "}")
            || trimmed.starts_with("fi;")
            || trimmed.starts_with("fi ");
        let top_level = depth == 0 && !opens && raw == raw.trim_start();
        let wanted = trimmed.starts_with("alias ") || trimmed.starts_with("export ");
        if top_level && wanted && !trimmed.ends_with('\\') && !bash_only(trimmed) {
            result.kept.push(trimmed.to_string());
        } else {
            result.skipped += 1;
        }
        if opens && !closes {
            depth += 1;
        } else if closes {
            depth = (depth - 1).max(0);
        }
    }
    result
}

/// Append the migrated lines to `~/.zshrc`. Returns how many lines were added.
pub fn migrate(home: &Path) -> Result<usize, String> {
    let bashrc = match std::fs::read_to_string(home.join(".bashrc")) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(format!("~/.bashrc: {e}")),
    };
    let zshrc_path = home.join(".zshrc");
    let existing = match std::fs::read_to_string(&zshrc_path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("~/.zshrc: {e}")),
    };
    if existing.contains(MIGRATION_MARKER) {
        return Ok(0);
    }
    let plan = plan_migration(&bashrc);
    if plan.kept.is_empty() {
        return Ok(0);
    }
    let mut text = existing;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!(
        "\n{MIGRATION_MARKER} ({} lines) ---\n",
        plan.kept.len()
    ));
    for line in &plan.kept {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str("# --- end of migrated lines ---\n");
    std::fs::write(&zshrc_path, text).map_err(|e| format!("~/.zshrc: {e}"))?;
    Ok(plan.kept.len())
}

/// Runs one command in the terminal; `Ok(false)` means it failed.
pub type Runner<'a> = &'a mut dyn FnMut(&str, &str) -> io::Result<bool>;

/// Apply the confirmed extras in order: backup, commands, ble.sh, migration,
/// myTerm's shell, login shell. Stops at the first failure so later steps never build
/// on a broken one. Returns the report lines and whether everything worked.
pub fn apply(extras: &Extras, home: &Path, config_path: &Path, run: Runner) -> (Vec<String>, bool) {
    let mut lines = Vec::new();
    if let Some(name) = &extras.backup {
        match backup(home, name) {
            Ok((dir, copied)) if copied.is_empty() => {
                lines.push(format!(
                    "Backup {name}: no shell files to keep ({})",
                    dir.display()
                ));
            }
            Ok((dir, copied)) => {
                lines.push(format!(
                    "Backup {name}: {} files in {}",
                    copied.len(),
                    dir.display()
                ));
            }
            Err(error) => {
                lines.push(format!("Backup failed: {error}. Nothing else was changed."));
                return (lines, false);
            }
        }
    }
    for cmd in &extras.commands {
        match run(&cmd.label, &cmd.command) {
            Ok(true) => lines.push(format!("Done: {}", cmd.label)),
            Ok(false) => {
                lines.push(format!(
                    "Failed: {}. The remaining steps were skipped.",
                    cmd.label
                ));
                return (lines, false);
            }
            Err(error) => {
                lines.push(format!("Could not run `{}`: {error}", cmd.label));
                return (lines, false);
            }
        }
    }
    if let Some(path) = &extras.blesh {
        match crate::blesh::enable(home, path) {
            Ok(true) => lines.push("ble.sh autocomplete enabled in ~/.bashrc.".to_string()),
            Ok(false) => lines.push("~/.bashrc already loads ble.sh.".to_string()),
            Err(error) => {
                lines.push(format!("Could not enable ble.sh: {error}"));
                return (lines, false);
            }
        }
    }
    if extras.migrate {
        match migrate(home) {
            Ok(0) => lines.push("Nothing to carry over from ~/.bashrc.".to_string()),
            Ok(count) => lines.push(format!("Carried {count} alias/export lines to ~/.zshrc.")),
            Err(error) => {
                lines.push(format!("Migration failed: {error}"));
                return (lines, false);
            }
        }
    }
    if let Some(shell) = &extras.save_shell {
        match myterm_core::Config::save_shell(config_path, shell) {
            Ok(()) => lines.push(format!(
                "myTerm will open {shell} (saved in {}).",
                config_path.display()
            )),
            Err(error) => {
                lines.push(format!("Could not save the shell: {error}"));
                return (lines, false);
            }
        }
    }
    if let Some(cmd) = &extras.login_shell {
        match run(&cmd.label, &cmd.command) {
            Ok(true) => lines.push(format!("Done: {}", cmd.label)),
            _ => {
                lines.push(format!("Failed: {}. Run it yourself later.", cmd.label));
                return (lines, false);
            }
        }
    }
    (lines, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    fn home() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "myterm-shellsetup-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn read(path: PathBuf) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn backup_names_are_plain_file_names() {
        assert!(valid_backup_name("before-zsh_2026.12"));
        for bad in ["", ".hidden", "a/b", "..", "with space", &"x".repeat(65)] {
            assert!(!valid_backup_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn backup_copies_existing_files_under_the_chosen_name() {
        let home = home();
        std::fs::write(home.join(".bashrc"), "alias a=b\n").unwrap();
        std::fs::create_dir_all(home.join(".config/fish")).unwrap();
        std::fs::write(home.join(".config/fish/config.fish"), "set x\n").unwrap();
        let (dir, copied) = backup(&home, "mine").unwrap();
        assert_eq!(dir, backup_dir(&home, "mine"));
        assert_eq!(copied, vec![".bashrc", ".config/fish/config.fish"]);
        assert_eq!(read(dir.join(".bashrc")), "alias a=b\n");
        assert_eq!(read(dir.join(".config/fish/config.fish")), "set x\n");
        assert_eq!(read(home.join(".bashrc")), "alias a=b\n");
    }

    #[test]
    fn backup_never_overwrites_an_existing_one_or_accepts_a_bad_name() {
        let home = home();
        std::fs::write(home.join(".bashrc"), "one\n").unwrap();
        backup(&home, "mine").unwrap();
        std::fs::write(home.join(".bashrc"), "two\n").unwrap();
        assert!(backup(&home, "mine")
            .unwrap_err()
            .contains("already exists"));
        assert_eq!(read(backup_dir(&home, "mine").join(".bashrc")), "one\n");
        assert!(backup(&home, "../x").unwrap_err().contains("not a valid"));
    }

    #[test]
    fn migration_keeps_only_top_level_aliases_and_exports() {
        let bashrc = "\
# my config
alias ll='ls -la'
export PATH=\"$HOME/bin:$PATH\"
export PS1='\\u@\\h $ '
export OSH_THEME=\"font\"
shopt -s histappend
if [ -f ~/.extra ]; then
  alias nested=true
fi
alias after='echo ok'
greet() {
  export INSIDE=1
}
export LONG=a\\
";
        let plan = plan_migration(bashrc);
        assert_eq!(
            plan.kept,
            vec![
                "alias ll='ls -la'",
                "export PATH=\"$HOME/bin:$PATH\"",
                "alias after='echo ok'"
            ]
        );
        assert!(plan.skipped >= 6);
    }

    #[test]
    fn migrating_appends_a_marked_block_and_leaves_bashrc_alone() {
        let home = home();
        std::fs::write(home.join(".bashrc"), "alias ll='ls -la'\nshopt -s x\n").unwrap();
        std::fs::write(home.join(".zshrc"), "# mine").unwrap();
        assert_eq!(migrate(&home).unwrap(), 1);
        let zshrc = read(home.join(".zshrc"));
        assert!(zshrc.starts_with("# mine\n"));
        assert!(zshrc.contains(MIGRATION_MARKER));
        assert!(zshrc.contains("alias ll='ls -la'\n"));
        assert!(!zshrc.contains("shopt"));
        assert_eq!(
            read(home.join(".bashrc")),
            "alias ll='ls -la'\nshopt -s x\n"
        );
        // A second run adds nothing.
        assert_eq!(migrate(&home).unwrap(), 0);
        assert_eq!(read(home.join(".zshrc")), zshrc);
    }

    #[test]
    fn migrating_without_a_bashrc_or_matches_changes_nothing() {
        let home = home();
        assert_eq!(migrate(&home).unwrap(), 0);
        assert!(!home.join(".zshrc").exists());
        std::fs::write(home.join(".bashrc"), "shopt -s x\n").unwrap();
        assert_eq!(migrate(&home).unwrap(), 0);
        assert!(!home.join(".zshrc").exists());
    }

    fn extras() -> Extras {
        Extras {
            backup: Some("b1".into()),
            commands: vec![
                Cmd {
                    label: "one".into(),
                    command: "echo 1".into(),
                },
                Cmd {
                    label: "two".into(),
                    command: "echo 2".into(),
                },
            ],
            blesh: None,
            migrate: true,
            save_shell: Some("zsh".into()),
            login_shell: Some(Cmd {
                label: "chsh".into(),
                command: "chsh -s zsh".into(),
            }),
        }
    }

    #[test]
    fn apply_runs_everything_in_order() {
        let home = home();
        std::fs::write(home.join(".bashrc"), "alias a=b\n").unwrap();
        let config = home.join(".config/myterm/config.toml");
        let mut ran = Vec::new();
        let mut run = |label: &str, _: &str| {
            ran.push(label.to_string());
            Ok(true)
        };
        let (lines, ok) = apply(&extras(), &home, &config, &mut run);
        assert!(ok, "{lines:?}");
        assert_eq!(ran, vec!["one", "two", "chsh"]);
        assert!(backup_dir(&home, "b1").join(".bashrc").is_file());
        assert!(read(home.join(".zshrc")).contains("alias a=b"));
        assert!(read(config).contains("shell = \"zsh\""));
    }

    #[test]
    fn apply_stops_at_the_first_failed_command() {
        let home = home();
        std::fs::write(home.join(".bashrc"), "alias a=b\n").unwrap();
        let config = home.join("config.toml");
        let mut run = |label: &str, _: &str| Ok(label != "one");
        let (lines, ok) = apply(&extras(), &home, &config, &mut run);
        assert!(!ok);
        assert!(lines.last().unwrap().starts_with("Failed: one"));
        assert!(!home.join(".zshrc").exists());
        assert!(!config.exists());
    }

    #[test]
    fn a_failed_backup_changes_nothing_else() {
        let home = home();
        std::fs::write(home.join(".bashrc"), "alias a=b\n").unwrap();
        backup(&home, "b1").unwrap();
        let mut ran = 0;
        let mut run = |_: &str, _: &str| {
            ran += 1;
            Ok(true)
        };
        let (lines, ok) = apply(&extras(), &home, &home.join("c.toml"), &mut run);
        assert!(!ok);
        assert!(lines[0].starts_with("Backup failed"));
        assert_eq!(ran, 0);
        assert!(!home.join(".zshrc").exists());
    }

    #[test]
    fn apply_wires_blesh_into_bashrc_after_the_commands() {
        let home = home();
        std::fs::write(home.join(".bashrc"), "alias a=b\n").unwrap();
        let extras = Extras {
            commands: vec![Cmd {
                label: "build".into(),
                command: "build".into(),
            }],
            blesh: Some(home.join(crate::blesh::USER_INSTALL)),
            ..Extras::default()
        };
        let mut order = Vec::new();
        let bashrc = home.join(".bashrc");
        let (lines, ok) = apply(&extras, &home, &home.join("c.toml"), &mut |label, _| {
            order.push((label.to_string(), read(bashrc.clone())));
            Ok(true)
        });
        assert!(ok, "{lines:?}");
        assert_eq!(
            order[0].1, "alias a=b\n",
            "the command runs before ~/.bashrc changes"
        );
        assert!(read(bashrc).contains("--noattach"));
        assert!(lines
            .iter()
            .any(|l| l.contains("ble.sh autocomplete enabled")));
    }
}
