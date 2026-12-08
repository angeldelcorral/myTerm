//! Help screen: where settings live and every keyboard shortcut.
//!
//! Drawn as a [`Grid`] like the other overlays so it needs no extra rendering
//! code and can be tested without a GPU.

use crate::grid::Grid;
use crate::overlay::{dim_attrs, title_attrs, write_line, write_wrapped};

/// Shortcuts as `(action, non-mac keys, mac keys)`.
const TABS_AND_PANES: &[(&str, &str, &str)] = &[
    ("New tab", "Ctrl+Shift+T", "Cmd+T"),
    (
        "Close pane (last pane closes the tab)",
        "Ctrl+Shift+W",
        "Cmd+W",
    ),
    (
        "Next / previous tab",
        "Ctrl+Tab / Ctrl+Shift+Tab",
        "Ctrl+Tab / Ctrl+Shift+Tab",
    ),
    ("Split side by side", "Ctrl+Shift+D", "Cmd+D"),
    ("Split stacked", "Ctrl+Shift+E", "Cmd+Shift+D"),
    (
        "Move focus between panes",
        "Ctrl+Shift+Arrows",
        "Cmd+Alt+Arrows",
    ),
    (
        "Resize the focused pane",
        "Ctrl+Shift+Alt+Arrows",
        "Cmd+Ctrl+Arrows",
    ),
    ("Copy the selection", "Ctrl+Shift+C", "Cmd+C"),
    ("Paste", "Ctrl+Shift+V", "Cmd+V"),
    (
        "Type in every pane of the tab (toggle)",
        "Ctrl+Shift+I",
        "Cmd+Shift+I",
    ),
];

const MOUSE: &[&str] = &[
    "Drag selects; double click a word, triple click a line",
    "Wheel scrolls the history; click a tab or pane; drag a divider",
    "Hold Shift to select while a program uses the mouse",
];

const SCREENS: &[(&str, &str)] = &[
    ("Settings (font, shell, themes, updates)", "Ctrl+,"),
    ("Choose your shell", "Ctrl+Shift+S"),
    (
        "Set up shell tools (oh-my-zsh, oh-my-posh...)",
        "Ctrl+Shift+O",
    ),
    ("Check for updates", "Ctrl+Shift+U"),
    ("This help", "F1 or Ctrl+Shift+H"),
];

/// Draw the help screen into a fresh `cols` x `rows` grid.
///
/// `mac` selects the Cmd-based bindings; `config_path` is where settings live.
pub fn render(mac: bool, config_path: &str, cols: usize, rows: usize) -> Grid {
    let mut grid = Grid::new(cols, rows, 0);
    let plain = Default::default();
    write_line(&mut grid, 0, "myTerm help", title_attrs());

    write_line(&mut grid, 2, "Settings", title_attrs());
    let settings_key = if mac { "Cmd+," } else { "Ctrl+," };
    let mut row = write_wrapped(
        &mut grid,
        3,
        &format!("  Press {settings_key} to change them on screen, or edit {config_path}"),
        plain,
    );
    row = write_wrapped(
        &mut grid,
        row,
        "  File changes apply the next time myTerm starts. The file may not exist yet: create it.",
        dim_attrs(),
    );
    row = write_wrapped(
        &mut grid,
        row,
        "  Every option is documented in docs/config.example.toml in the repository.",
        dim_attrs(),
    );

    row += 1;
    write_line(&mut grid, row, "Screens", title_attrs());
    row += 1;
    for (what, keys) in SCREENS {
        write_line(&mut grid, row, &format!("  {keys:<22}{what}"), plain);
        row += 1;
    }

    row += 1;
    write_line(&mut grid, row, "Tabs and panes", title_attrs());
    row += 1;
    for (what, other, apple) in TABS_AND_PANES {
        let keys = if mac { apple } else { other };
        write_line(&mut grid, row, &format!("  {keys:<26}{what}"), plain);
        row += 1;
    }

    row += 1;
    write_line(&mut grid, row, "Mouse", title_attrs());
    row += 1;
    for line in MOUSE {
        write_line(&mut grid, row, &format!("  {line}"), plain);
        row += 1;
    }

    write_line(
        &mut grid,
        row + 1,
        "Esc, Enter or F1 closes this screen.",
        dim_attrs(),
    );
    grid
}

#[cfg(test)]
mod tests {
    use super::render;

    fn text(mac: bool, cols: usize, rows: usize) -> String {
        let grid = render(mac, "/home/u/.config/myterm/config.toml", cols, rows);
        (0..grid.rows())
            .map(|r| {
                grid.screen()[r]
                    .iter()
                    .map(|c| c.ch)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn shows_config_path_screens_and_shortcuts() {
        let screen = text(false, 100, 50);
        assert!(screen.contains("myTerm help"));
        assert!(screen.contains("/home/u/.config/myterm/config.toml"));
        assert!(screen.contains("Ctrl+Shift+S"));
        assert!(screen.contains("F1 or Ctrl+Shift+H"));
        assert!(screen.contains("Ctrl+Shift+T"));
        assert!(screen.contains("Ctrl+Shift+V"));
        assert!(screen.contains("Hold Shift to select"));
        assert!(screen.contains("Esc, Enter or F1 closes this screen."));
    }

    #[test]
    fn mac_shows_cmd_bindings() {
        let screen = text(true, 100, 50);
        assert!(screen.contains("Cmd+T"));
        assert!(!screen.contains("Ctrl+Shift+W"));
    }

    #[test]
    fn tiny_screens_do_not_panic() {
        let _ = text(false, 5, 2);
        let _ = text(true, 1, 1);
    }
}
