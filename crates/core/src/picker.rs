//! Shell picker: selection state and a text screen for the overlay menu.
//!
//! The picker is renderer-agnostic. It produces a [`Grid`] so the same text
//! pipeline that draws the terminal can draw the menu, and it can be tested
//! without a GPU.

use crate::cell::Attrs;
use crate::grid::Grid;
use crate::overlay::{dim_attrs, title_attrs, write_line, ACCENT};
const TITLE: &str = "Select shell";
const HINT: &str = "Up/Down move  Enter confirm  Esc cancel";

/// Selection state over a list of shell names or paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellPicker {
    shells: Vec<String>,
    selected: usize,
    /// Index of the shell that was running when the picker opened.
    initial: usize,
}

impl ShellPicker {
    /// Build a picker over `shells` with `current` preselected.
    ///
    /// `current` is matched by file name (so `/usr/bin/zsh` selects `zsh`).
    /// When it is not in the list it is added first, so the running shell is
    /// always selectable.
    pub fn new(mut shells: Vec<String>, current: &str) -> Self {
        let current_name = shell_name(current);
        let selected = match shells.iter().position(|s| shell_name(s) == current_name) {
            Some(index) => index,
            None => {
                shells.insert(0, current.to_string());
                0
            }
        };
        Self {
            shells,
            selected,
            initial: selected,
        }
    }

    /// The shells offered, in display order.
    pub fn shells(&self) -> &[String] {
        &self.shells
    }

    /// Index of the highlighted entry.
    pub fn selected_index(&self) -> usize {
        self.selected
    }

    /// True when the highlighted shell differs from the one already running.
    pub fn changed(&self) -> bool {
        self.selected != self.initial
    }

    /// The highlighted shell.
    pub fn selected(&self) -> &str {
        &self.shells[self.selected]
    }

    /// Move the highlight down, wrapping to the top.
    pub fn select_next(&mut self) {
        self.selected = (self.selected + 1) % self.shells.len();
    }

    /// Move the highlight up, wrapping to the bottom.
    pub fn select_previous(&mut self) {
        self.selected = (self.selected + self.shells.len() - 1) % self.shells.len();
    }

    /// Draw the menu into a fresh `cols` x `rows` grid.
    pub fn render(&self, cols: usize, rows: usize) -> Grid {
        let mut grid = Grid::new(cols, rows, 0);
        let plain = Attrs::default();
        let title = title_attrs();
        let dim = dim_attrs();

        write_line(&mut grid, 0, TITLE, title);
        write_line(&mut grid, 1, HINT, dim);
        for (index, shell) in self.shells.iter().enumerate() {
            let row = index + 3;
            if row >= rows {
                break;
            }
            if index == self.selected {
                let attrs = Attrs {
                    fg: ACCENT,
                    bold: true,
                    ..Attrs::default()
                };
                write_line(&mut grid, row, &format!("> {}", shell_label(shell)), attrs);
            } else {
                write_line(&mut grid, row, &format!("  {}", shell_label(shell)), plain);
            }
        }
        grid
    }
}

/// A short explanation for shells that are easy to confuse, or `None`.
///
/// `pwsh` and `powershell` are different programs with different profiles, so
/// every place that lists shells shows this next to the name.
pub fn shell_hint(shell: &str) -> Option<&'static str> {
    let name = shell_name(shell).to_ascii_lowercase();
    match name.strip_suffix(".exe").unwrap_or(&name) {
        "pwsh" => Some("PowerShell 7, loads your $PROFILE"),
        "powershell" => Some("Windows PowerShell 5.1, a different $PROFILE than pwsh"),
        _ => None,
    }
}

/// `shell` with its hint, as one line of a menu.
pub fn shell_label(shell: &str) -> String {
    match shell_hint(shell) {
        Some(hint) => format!("{shell}  {hint}"),
        None => shell.to_string(),
    }
}

/// File name of a shell path without a Windows `.exe` suffix.
fn shell_name(shell: &str) -> &str {
    let name = shell.rsplit(['/', '\\']).next().unwrap_or(shell);
    name.strip_suffix(".exe").unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    fn row_text(grid: &Grid, row: usize) -> String {
        grid.screen()[row]
            .iter()
            .map(|c| c.ch)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    #[test]
    fn preselects_current_shell_by_file_name() {
        let picker = ShellPicker::new(names(&["bash", "zsh", "fish"]), "/usr/bin/zsh");
        assert_eq!(picker.selected(), "zsh");
        assert_eq!(picker.selected_index(), 1);
    }

    #[test]
    fn adds_current_shell_when_not_detected() {
        let picker = ShellPicker::new(names(&["bash"]), "/opt/custom/nu");
        assert_eq!(picker.shells(), ["/opt/custom/nu", "bash"]);
        assert_eq!(picker.selected(), "/opt/custom/nu");
    }

    #[test]
    fn windows_exe_suffix_and_backslashes_are_ignored() {
        let picker = ShellPicker::new(
            names(&["cmd", "pwsh"]),
            r"C:\Program Files\PowerShell\pwsh.exe",
        );
        assert_eq!(picker.selected(), "pwsh");
    }

    #[test]
    fn changed_is_false_until_another_shell_is_highlighted() {
        let mut picker = ShellPicker::new(names(&["bash", "zsh"]), "bash");
        assert!(!picker.changed());
        picker.select_next();
        assert!(picker.changed());
        picker.select_next();
        assert!(!picker.changed());
    }

    #[test]
    fn selection_wraps_in_both_directions() {
        let mut picker = ShellPicker::new(names(&["bash", "zsh"]), "bash");
        picker.select_previous();
        assert_eq!(picker.selected(), "zsh");
        picker.select_next();
        assert_eq!(picker.selected(), "bash");
    }

    #[test]
    fn render_marks_only_the_selected_row() {
        let picker = ShellPicker::new(names(&["bash", "zsh"]), "zsh");
        let grid = picker.render(40, 10);
        assert_eq!(row_text(&grid, 0), "Select shell");
        assert_eq!(row_text(&grid, 3), "  bash");
        assert_eq!(row_text(&grid, 4), "> zsh");
        assert!(grid.cell(4, 0).attrs.bold);
        assert!(!grid.cell(3, 0).attrs.bold);
    }

    #[test]
    fn hints_tell_powershell_7_from_windows_powershell() {
        let pwsh = shell_hint("pwsh").expect("pwsh has a hint");
        let old = shell_hint("powershell").expect("powershell has a hint");
        assert!(pwsh.contains("PowerShell 7"), "{pwsh}");
        assert!(old.contains("5.1"), "{old}");
        assert_ne!(pwsh, old);
    }

    #[test]
    fn hints_match_paths_and_exe_suffixes_and_skip_other_shells() {
        assert_eq!(
            shell_hint(r"C:\Program Files\PowerShell\7\pwsh.exe"),
            shell_hint("pwsh")
        );
        assert_eq!(shell_hint("PowerShell.EXE"), shell_hint("powershell"));
        assert_eq!(shell_hint("bash"), None);
    }

    #[test]
    fn render_shows_the_hint_after_the_shell_name() {
        let picker = ShellPicker::new(names(&["pwsh", "bash"]), "pwsh");
        let grid = picker.render(80, 10);
        let hint = shell_hint("pwsh").unwrap();
        assert_eq!(row_text(&grid, 3), format!("> pwsh  {hint}"));
        assert_eq!(row_text(&grid, 4), "  bash");
    }

    #[test]
    fn render_clips_to_a_small_screen_without_panicking() {
        let picker = ShellPicker::new(names(&["bash", "zsh", "fish"]), "bash");
        let grid = picker.render(6, 4);
        assert_eq!(row_text(&grid, 0), "Select");
        assert_eq!(row_text(&grid, 3), "> bash");
    }
}
