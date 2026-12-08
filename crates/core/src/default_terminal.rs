//! Making myTerm the default terminal on Linux.
//!
//! `xdg-terminal-exec` (what launchers and file managers use to open a
//! terminal) reads a preference list named `xdg-terminals.list`, optionally
//! prefixed by the desktop (`hyprland-xdg-terminals.list`, which wins). Its
//! lines are desktop entry ids, `#` starts a comment, and the first usable one
//! is the terminal used.
//!
//! The text edits are pure so they can be tested; the file functions take the
//! directory explicitly for the same reason.

use std::io;
use std::path::{Path, PathBuf};

/// The desktop entry id the installer registers for myTerm.
pub const DESKTOP_ID: &str = "myterm.desktop";

const GENERIC_LIST: &str = "xdg-terminals.list";

/// The id an entry line names, with the `+`/`-` prefix removed. Comments and
/// blank lines name nothing.
fn entry_of(line: &str) -> Option<&str> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    Some(line.trim_start_matches(['+', '-']))
}

/// Whether `line` is an entry that switches `DESKTOP_ID` off.
fn is_disabled(line: &str) -> bool {
    line.trim().starts_with('-')
}

/// The first entry that is in use: the terminal `xdg-terminal-exec` tries first.
pub fn first_entry(text: &str) -> Option<&str> {
    text.lines()
        .filter(|line| !is_disabled(line))
        .find_map(entry_of)
}

/// `text` with myTerm as the first entry. Other entries and all comments are
/// kept, in order; an existing mention of myTerm is moved rather than repeated.
pub fn with_myterm_first(text: &str) -> String {
    let mut out = String::new();
    let mut inserted = false;
    for line in text.lines() {
        if entry_of(line) == Some(DESKTOP_ID) {
            continue;
        }
        if !inserted && entry_of(line).is_some() {
            out.push_str(DESKTOP_ID);
            out.push('\n');
            inserted = true;
        }
        out.push_str(line);
        out.push('\n');
    }
    if !inserted {
        out.push_str(DESKTOP_ID);
        out.push('\n');
    }
    out
}

/// `text` without any mention of myTerm, so the next entry takes over.
pub fn without_myterm(text: &str) -> String {
    text.lines()
        .filter(|line| entry_of(line) != Some(DESKTOP_ID))
        .fold(String::new(), |mut out, line| {
            out.push_str(line);
            out.push('\n');
            out
        })
}

/// The preference files in `config_dir` that apply to `desktops` (the value of
/// `XDG_CURRENT_DESKTOP`), most specific first, ending with the generic one.
/// Only the generic file is always listed; the others when they exist.
pub fn list_files(config_dir: &Path, desktops: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = desktops
        .split(':')
        .map(|d| d.trim().to_lowercase())
        .filter(|d| !d.is_empty())
        .map(|d| config_dir.join(format!("{d}-{GENERIC_LIST}")))
        .filter(|path| path.is_file())
        .collect();
    files.push(config_dir.join(GENERIC_LIST));
    files
}

/// Whether myTerm is the terminal `xdg-terminal-exec` would pick: the first
/// file with any entry decides.
pub fn is_default(config_dir: &Path, desktops: &str) -> bool {
    list_files(config_dir, desktops)
        .iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .find_map(|text| first_entry(&text).map(|entry| entry == DESKTOP_ID))
        .unwrap_or(false)
}

fn rewrite(path: &Path, edit: impl Fn(&str) -> String) -> io::Result<()> {
    let existing = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err),
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("list.tmp");
    std::fs::write(&tmp, edit(&existing))?;
    std::fs::rename(&tmp, path)
}

/// Put myTerm first in every preference file that applies, creating the
/// generic one when missing.
pub fn make_default(config_dir: &Path, desktops: &str) -> io::Result<()> {
    list_files(config_dir, desktops)
        .iter()
        .try_for_each(|path| rewrite(path, with_myterm_first))
}

/// Take myTerm out of the preference files that exist, so the next terminal
/// in the list is used again. Files that do not exist are not created.
pub fn clear_default(config_dir: &Path, desktops: &str) -> io::Result<()> {
    list_files(config_dir, desktops)
        .iter()
        .filter(|path| path.is_file())
        .try_for_each(|path| rewrite(path, without_myterm))
}

/// Whether a desktop entry for myTerm exists in one of `data_dirs`
/// (`.../share`), which is what makes the id usable at all.
pub fn entry_installed(data_dirs: &[PathBuf]) -> bool {
    data_dirs
        .iter()
        .any(|dir| dir.join("applications").join(DESKTOP_ID).is_file())
}

/// `$XDG_CONFIG_HOME` or `~/.config`.
pub fn user_config_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// The data directories to look for the desktop entry in.
pub fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    match std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        Some(home) => dirs.push(PathBuf::from(home)),
        None => {
            if let Some(home) = std::env::var_os("HOME") {
                dirs.push(PathBuf::from(home).join(".local/share"));
            }
        }
    }
    let system = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let system = if system.is_empty() {
        "/usr/local/share:/usr/share".to_string()
    } else {
        system
    };
    dirs.extend(
        system
            .split(':')
            .filter(|d| !d.is_empty())
            .map(PathBuf::from),
    );
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("myterm-dt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn first_entry_skips_comments_blanks_and_disabled_entries() {
        let text = "# preference\n\n-Foo.desktop\nAlacritty.desktop\nkitty.desktop\n";
        assert_eq!(first_entry(text), Some("Alacritty.desktop"));
        assert_eq!(first_entry("# only a comment\n"), None);
    }

    #[test]
    fn myterm_goes_before_the_first_entry_and_keeps_the_rest() {
        let text = "# Terminal preference\nAlacritty.desktop\nkitty.desktop\n";
        assert_eq!(
            with_myterm_first(text),
            "# Terminal preference\nmyterm.desktop\nAlacritty.desktop\nkitty.desktop\n"
        );
    }

    #[test]
    fn an_existing_mention_is_moved_not_repeated() {
        let text = "Alacritty.desktop\nmyterm.desktop\n";
        assert_eq!(
            with_myterm_first(text),
            "myterm.desktop\nAlacritty.desktop\n"
        );
        let disabled = "-myterm.desktop\nAlacritty.desktop\n";
        assert_eq!(
            with_myterm_first(disabled),
            "myterm.desktop\nAlacritty.desktop\n"
        );
    }

    #[test]
    fn it_is_idempotent_and_works_on_an_empty_file() {
        assert_eq!(with_myterm_first(""), "myterm.desktop\n");
        let once = with_myterm_first("Alacritty.desktop\n");
        assert_eq!(with_myterm_first(&once), once);
    }

    #[test]
    fn a_comment_only_file_gets_the_entry_after_the_comments() {
        assert_eq!(
            with_myterm_first("# nothing yet\n"),
            "# nothing yet\nmyterm.desktop\n"
        );
    }

    #[test]
    fn without_myterm_leaves_everything_else() {
        let text = "# c\nmyterm.desktop\nAlacritty.desktop\n";
        assert_eq!(without_myterm(text), "# c\nAlacritty.desktop\n");
    }

    #[test]
    fn make_default_creates_the_file_and_is_default_sees_it() {
        let dir = scratch("create");
        assert!(!is_default(&dir, "Hyprland"));
        make_default(&dir, "Hyprland").unwrap();
        assert!(is_default(&dir, "Hyprland"));
        assert_eq!(
            std::fs::read_to_string(dir.join("xdg-terminals.list")).unwrap(),
            "myterm.desktop\n"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_desktop_specific_file_wins_so_it_is_updated_too() {
        let dir = scratch("desktop");
        std::fs::write(dir.join("xdg-terminals.list"), "Alacritty.desktop\n").unwrap();
        std::fs::write(dir.join("hyprland-xdg-terminals.list"), "kitty.desktop\n").unwrap();
        assert!(!is_default(&dir, "Hyprland"));
        make_default(&dir, "Hyprland").unwrap();
        assert!(is_default(&dir, "Hyprland"));
        assert_eq!(
            std::fs::read_to_string(dir.join("hyprland-xdg-terminals.list")).unwrap(),
            "myterm.desktop\nkitty.desktop\n"
        );
        // A desktop that has no file of its own reads the generic one.
        assert!(is_default(&dir, "GNOME"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn clear_default_restores_the_next_terminal_and_creates_nothing() {
        let dir = scratch("clear");
        std::fs::write(
            dir.join("xdg-terminals.list"),
            "myterm.desktop\nAlacritty.desktop\n",
        )
        .unwrap();
        clear_default(&dir, "Hyprland").unwrap();
        assert!(!is_default(&dir, "Hyprland"));
        assert_eq!(
            std::fs::read_to_string(dir.join("xdg-terminals.list")).unwrap(),
            "Alacritty.desktop\n"
        );
        assert!(!dir.join("hyprland-xdg-terminals.list").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_entry_counts_as_installed_only_where_the_file_is() {
        let dir = scratch("installed");
        let share = dir.join("share");
        std::fs::create_dir_all(share.join("applications")).unwrap();
        assert!(!entry_installed(std::slice::from_ref(&share)));
        std::fs::write(share.join("applications").join(DESKTOP_ID), "").unwrap();
        assert!(entry_installed(&[dir.join("none"), share]));
        let _ = std::fs::remove_dir_all(dir);
    }
}
