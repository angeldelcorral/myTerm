//! Help screen: where settings live and every keyboard shortcut.
//!
//! Drawn as a [`Grid`] like the other overlays so it needs no extra rendering
//! code and can be tested without a GPU.

use crate::grid::Grid;
use crate::keymap::{Chord, Command, Key, Keymap};
use crate::layout::Direction;
use crate::overlay::{dim_attrs, title_attrs, write_line, write_wrapped};

/// Rows of "Tabs and panes": a label and the commands whose keys it shows.
/// Directions share one row when their keys differ only by the arrow.
const TABS_AND_PANES: &[(&str, &[Command])] = &[
    ("New tab", &[Command::NewTab]),
    (
        "Close pane (last pane closes the tab)",
        &[Command::ClosePane],
    ),
    ("Next tab", &[Command::NextTab]),
    ("Previous tab", &[Command::PreviousTab]),
    ("Split side by side", &[Command::SplitSideBySide]),
    ("Split stacked", &[Command::SplitStacked]),
    (
        "Turn the split (side by side / stacked)",
        &[Command::ToggleSplit],
    ),
    (
        "Move focus between panes",
        &[
            Command::Focus(Direction::Left),
            Command::Focus(Direction::Right),
            Command::Focus(Direction::Up),
            Command::Focus(Direction::Down),
        ],
    ),
    (
        "Resize the focused pane",
        &[
            Command::Resize(Direction::Left),
            Command::Resize(Direction::Right),
            Command::Resize(Direction::Up),
            Command::Resize(Direction::Down),
        ],
    ),
    ("Copy the selection", &[Command::Copy]),
    ("Paste", &[Command::Paste]),
    (
        "Type in every pane of the tab (toggle)",
        &[Command::Broadcast],
    ),
];

/// The keys of `commands` as one text: `Ctrl+Shift+Arrows` when four
/// directions differ only by the arrow, otherwise each command's keys.
fn keys_of(keymap: &Keymap, commands: &[Command]) -> String {
    if let [Command::Focus(_) | Command::Resize(_), ..] = commands {
        let firsts: Vec<Option<&Chord>> =
            commands.iter().map(|c| keymap.chords(*c).first()).collect();
        if let Some(Some(left)) = firsts.first() {
            let same = firsts.iter().all(|c| {
                c.is_some_and(|c| {
                    (c.ctrl, c.shift, c.alt, c.sup) == (left.ctrl, left.shift, left.alt, left.sup)
                })
            });
            let arrows = firsts.iter().zip(commands).all(|(c, command)| {
                let direction = match command {
                    Command::Focus(d) | Command::Resize(d) => *d,
                    _ => return false,
                };
                c.is_some_and(|c| c.key == Key::Arrow(direction))
            });
            if same && arrows {
                let text = left.display(keymap.is_mac());
                return format!("{}Arrows", text.trim_end_matches("Left"));
            }
        }
    }
    commands
        .iter()
        .map(|c| keymap.keys_text(*c))
        .collect::<Vec<_>>()
        .join(" / ")
}

const MOUSE: &[&str] = &[
    "Drag selects; double click a word, triple click a line",
    "Wheel scrolls the history; click a tab or pane; drag a divider",
    "Pane header: click x to close, drag it to move the pane",
    "Hold Shift to select while a program uses the mouse",
];

/// Draw the help screen into a fresh `cols` x `rows` grid.
///
/// `keymap` holds the shortcuts in effect; `config_path` is where settings live.
pub fn render(keymap: &Keymap, config_path: &str, cols: usize, rows: usize) -> Grid {
    let mut grid = Grid::new(cols, rows, 0);
    let plain = Default::default();
    write_line(&mut grid, 0, "myTerm help", title_attrs());

    write_line(&mut grid, 2, "Settings", title_attrs());
    let settings_key = keymap.keys_text(Command::Settings);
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
    for command in Command::ALL.into_iter().filter(|c| c.is_screen()) {
        let keys = keymap.keys_text(command);
        let what = command.describe();
        write_line(&mut grid, row, &format!("  {keys:<22}{what}"), plain);
        row += 1;
    }

    row += 1;
    write_line(&mut grid, row, "Tabs and panes", title_attrs());
    row += 1;
    let rows_keys: Vec<String> = TABS_AND_PANES
        .iter()
        .map(|(_, commands)| keys_of(keymap, commands))
        .collect();
    // Wide enough for the longest keys, so a long chord never touches its label.
    let width = rows_keys
        .iter()
        .map(|k| k.chars().count())
        .max()
        .unwrap_or(0)
        + 2;
    for ((what, _), keys) in TABS_AND_PANES.iter().zip(&rows_keys) {
        write_line(&mut grid, row, &format!("  {keys:<width$}{what}"), plain);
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
    write_wrapped(
        &mut grid,
        row + 2,
        "Change shortcuts under [keys] in config.toml; `myterm --shortcuts` checks them.",
        dim_attrs(),
    );
    grid
}

#[cfg(test)]
mod tests {
    use super::{render, Keymap};

    fn text(mac: bool, cols: usize, rows: usize) -> String {
        let grid = render(
            &Keymap::defaults(mac),
            "/home/u/.config/myterm/config.toml",
            cols,
            rows,
        );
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
        assert!(screen.contains("F1 / Ctrl+Shift+H"));
        assert!(screen.contains("Ctrl+Shift+Arrows"));
        assert!(screen.contains("Ctrl+Shift+O"));
        assert!(screen.contains("Ctrl+Shift+I"));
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
    fn the_help_shows_the_shortcuts_in_effect() {
        use crate::keymap::KeyBinding;
        let mut keys = std::collections::BTreeMap::new();
        keys.insert("new-tab".to_string(), KeyBinding::One("Ctrl+Alt+N".into()));
        let (map, _) = Keymap::new(false, &keys);
        let grid = render(&map, "/c.toml", 100, 50);
        let screen: String = (0..grid.rows())
            .flat_map(|r| grid.screen()[r].iter().map(|c| c.ch).chain(Some('\n')))
            .collect();
        assert!(screen.contains("Ctrl+Alt+N"));
        assert!(!screen.contains("Ctrl+Shift+T "), "the old chord is gone");
    }

    #[test]
    fn long_keys_never_touch_their_label() {
        let screen = text(false, 100, 50);
        assert!(screen.contains("Ctrl+PageUp  Previous tab"));
    }

    #[test]
    fn tiny_screens_do_not_panic() {
        let _ = text(false, 5, 2);
        let _ = text(true, 1, 1);
    }
}
