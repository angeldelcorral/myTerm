//! First-run welcome screen.
//!
//! Drawn as a [`Grid`] like the other overlays so it needs no extra rendering
//! code and can be tested without a GPU.

use crate::grid::Grid;
use crate::keymap::{Command, Keymap};
use crate::overlay::{dim_attrs, title_attrs, write_line, write_wrapped};

/// The first chord of `command`, or `unbound`.
fn first_keys(keymap: &Keymap, command: Command) -> String {
    keymap
        .chords(command)
        .first()
        .map_or_else(|| "unbound".to_string(), |c| c.display(keymap.is_mac()))
}

/// Draw the welcome screen into a fresh `cols` x `rows` grid.
///
/// `os` and `shell` describe what was detected; `config_path` is where
/// settings will live. `offer_default` adds the choice to make myTerm the
/// default terminal, which only some systems can do.
pub fn render(
    os: &str,
    shell: &str,
    config_path: &str,
    offer_default: bool,
    keymap: &Keymap,
    cols: usize,
    rows: usize,
) -> Grid {
    let mut grid = Grid::new(cols, rows, 0);
    let plain = Default::default();
    write_line(&mut grid, 0, "Welcome to myTerm", title_attrs());
    write_line(
        &mut grid,
        2,
        &format!("Detected: {os}   Current shell: {shell}"),
        dim_attrs(),
    );
    write_line(&mut grid, 4, "  S      Choose your shell", plain);
    write_line(
        &mut grid,
        5,
        "  I      Set up shell tools (oh-my-bash, oh-my-zsh, oh-my-posh)",
        plain,
    );
    let mut next = 6;
    if offer_default {
        write_line(
            &mut grid,
            next,
            "  D      Make myTerm the default terminal",
            plain,
        );
        next += 1;
    }
    write_line(
        &mut grid,
        next,
        "  Enter  Continue with the defaults",
        plain,
    );
    write_line(
        &mut grid,
        next + 2,
        &format!(
            "Any time: {} (shell), {} (tools), {} (help and shortcuts).",
            first_keys(keymap, Command::ShellPicker),
            first_keys(keymap, Command::SetupMenu),
            first_keys(keymap, Command::Help),
        ),
        dim_attrs(),
    );
    write_wrapped(
        &mut grid,
        next + 3,
        &format!("Settings live in {config_path}. This screen appears only once."),
        dim_attrs(),
    );
    grid
}

#[cfg(test)]
mod tests {
    use super::render;

    fn text(cols: usize, rows: usize) -> String {
        screen_text(false, cols, rows)
    }

    fn screen_text(offer_default: bool, cols: usize, rows: usize) -> String {
        let grid = render(
            "Linux",
            "bash",
            "/home/u/.config/myterm/config.toml",
            offer_default,
            &crate::keymap::Keymap::defaults(false),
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
    fn shows_detection_choices_and_where_settings_live() {
        let screen = text(100, 14);
        assert!(screen.contains("Welcome to myTerm"));
        assert!(screen.contains("Detected: Linux   Current shell: bash"));
        assert!(screen.contains("S      Choose your shell"));
        assert!(screen.contains("I      Set up shell tools"));
        assert!(screen.contains("Enter  Continue with the defaults"));
        assert!(screen.contains("/home/u/.config/myterm/config.toml"));
    }

    #[test]
    fn the_default_terminal_choice_is_shown_only_when_offered() {
        assert!(!text(100, 14).contains("default terminal"));
        let offered = screen_text(true, 100, 14);
        assert!(offered.contains("D      Make myTerm the default terminal"));
        assert!(offered.contains("Enter  Continue with the defaults"));
        assert!(offered.contains("/home/u/.config/myterm/config.toml"));
    }

    #[test]
    fn tiny_screens_do_not_panic() {
        let _ = text(5, 2);
        let _ = text(1, 1);
    }
}
