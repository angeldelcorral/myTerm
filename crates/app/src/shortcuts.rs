//! The keyboard shortcuts for tabs and panes.
//!
//! The bindings themselves are data, in [`Keymap`]. This module turns a key
//! press into a [`Chord`], looks it up, and adds the tab digits, which are not
//! configurable. Anything that is not bound is left alone, so it reaches the
//! program running in the terminal exactly as before.

use myterm_core::keymap::{Chord, Command, Key as ChordKey, Keymap};
use myterm_core::layout::{Axis, Direction};
use winit::keyboard::{Key, ModifiersState, NamedKey};

/// Something a shortcut asks the window to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    NewTab,
    /// Close the focused pane; the last pane of a tab closes the tab.
    ClosePane,
    NextTab,
    PreviousTab,
    /// Go to a tab, counting from 0.
    SelectTab(usize),
    Split(Axis),
    /// Turn the split holding the focused pane from side by side to stacked, or back.
    ToggleSplit,
    FocusPane(Direction),
    ResizePane(Direction),
    /// Copy the selected text to the clipboard.
    Copy,
    /// Type the clipboard's text into the focused pane.
    Paste,
    /// Send what is typed to every pane of the active tab, or stop doing so.
    Broadcast,
}

/// The chord of a key press, or `None` for a key no chord can name.
pub fn chord_of(key: &Key, mods: ModifiersState) -> Option<Chord> {
    let named = match key {
        Key::Character(text) => {
            let mut chars = text.chars();
            let first = chars.next()?;
            chars.next().is_none().then_some(ChordKey::Char(first))?
        }
        Key::Named(NamedKey::Tab) => ChordKey::Tab,
        Key::Named(NamedKey::PageUp) => ChordKey::PageUp,
        Key::Named(NamedKey::PageDown) => ChordKey::PageDown,
        Key::Named(NamedKey::ArrowLeft) => ChordKey::Arrow(Direction::Left),
        Key::Named(NamedKey::ArrowRight) => ChordKey::Arrow(Direction::Right),
        Key::Named(NamedKey::ArrowUp) => ChordKey::Arrow(Direction::Up),
        Key::Named(NamedKey::ArrowDown) => ChordKey::Arrow(Direction::Down),
        Key::Named(NamedKey::F1) => ChordKey::F(1),
        Key::Named(NamedKey::F2) => ChordKey::F(2),
        Key::Named(NamedKey::F3) => ChordKey::F(3),
        Key::Named(NamedKey::F4) => ChordKey::F(4),
        Key::Named(NamedKey::F5) => ChordKey::F(5),
        Key::Named(NamedKey::F6) => ChordKey::F(6),
        Key::Named(NamedKey::F7) => ChordKey::F(7),
        Key::Named(NamedKey::F8) => ChordKey::F(8),
        Key::Named(NamedKey::F9) => ChordKey::F(9),
        Key::Named(NamedKey::F10) => ChordKey::F(10),
        Key::Named(NamedKey::F11) => ChordKey::F(11),
        Key::Named(NamedKey::F12) => ChordKey::F(12),
        _ => return None,
    };
    Some(Chord::of_press(
        mods.control_key(),
        mods.shift_key(),
        mods.alt_key(),
        mods.super_key(),
        named,
    ))
}

/// What a command does to tabs and panes. The commands that open a screen
/// are the application's own and map to nothing here.
fn action_of(command: Command) -> Option<Action> {
    Some(match command {
        Command::NewTab => Action::NewTab,
        Command::ClosePane => Action::ClosePane,
        Command::NextTab => Action::NextTab,
        Command::PreviousTab => Action::PreviousTab,
        Command::SplitSideBySide => Action::Split(Axis::SideBySide),
        Command::SplitStacked => Action::Split(Axis::Stacked),
        Command::ToggleSplit => Action::ToggleSplit,
        Command::Focus(dir) => Action::FocusPane(dir),
        Command::Resize(dir) => Action::ResizePane(dir),
        Command::Copy => Action::Copy,
        Command::Paste => Action::Paste,
        Command::Broadcast => Action::Broadcast,
        Command::Settings
        | Command::ShellPicker
        | Command::SetupMenu
        | Command::CheckUpdates
        | Command::Help => return None,
    })
}

/// A digit from 1 to 9 as a tab index counting from 0.
fn tab_digit(key: &Key) -> Option<Action> {
    let Key::Character(text) = key else {
        return None;
    };
    let digit = text.chars().next()?.to_digit(10)?;
    (text.chars().count() == 1 && (1..=9).contains(&digit))
        .then(|| Action::SelectTab(digit as usize - 1))
}

/// The action bound to this key press, if any. `mac` selects the Cmd digits
/// that pick a tab; every other platform uses Alt.
pub fn action_for(key: &Key, mods: ModifiersState, mac: bool, keymap: &Keymap) -> Option<Action> {
    if let Some(command) = chord_of(key, mods).and_then(|chord| keymap.lookup(&chord)) {
        return action_of(command);
    }
    let (ctrl, shift, alt, sup) = (
        mods.control_key(),
        mods.shift_key(),
        mods.alt_key(),
        mods.super_key(),
    );
    let digits = if mac {
        sup && !ctrl && !alt && !shift
    } else {
        alt && !ctrl && !shift && !sup
    };
    digits.then(|| tab_digit(key)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: ModifiersState = ModifiersState::CONTROL;
    const SHIFT: ModifiersState = ModifiersState::SHIFT;
    const ALT: ModifiersState = ModifiersState::ALT;
    const SUPER: ModifiersState = ModifiersState::SUPER;

    fn ch(c: &str) -> Key {
        Key::Character(c.into())
    }
    fn go(key: Key, mods: ModifiersState, mac: bool) -> Option<Action> {
        action_for(&key, mods, mac, &Keymap::defaults(mac))
    }
    fn arrow(d: Direction) -> Key {
        Key::Named(match d {
            Direction::Left => NamedKey::ArrowLeft,
            Direction::Right => NamedKey::ArrowRight,
            Direction::Up => NamedKey::ArrowUp,
            Direction::Down => NamedKey::ArrowDown,
        })
    }
    const ALL: [Direction; 4] = [
        Direction::Left,
        Direction::Right,
        Direction::Up,
        Direction::Down,
    ];

    #[test]
    fn broadcast_toggles_with_ctrl_shift_i_and_cmd_shift_i() {
        assert_eq!(go(ch("I"), CTRL | SHIFT, false), Some(Action::Broadcast));
        assert_eq!(go(ch("i"), SUPER | SHIFT, true), Some(Action::Broadcast));
        assert_eq!(go(ch("i"), CTRL, false), None);
    }

    #[test]
    fn ctrl_shift_letters_drive_tabs_and_splits_off_macos() {
        let m = CTRL | SHIFT;
        assert_eq!(go(ch("T"), m, false), Some(Action::NewTab));
        assert_eq!(
            go(ch("t"), m, false),
            Some(Action::NewTab),
            "caps lock or layout may send lowercase"
        );
        assert_eq!(go(ch("W"), m, false), Some(Action::ClosePane));
        assert_eq!(go(ch("D"), m, false), Some(Action::Split(Axis::SideBySide)));
        assert_eq!(go(ch("E"), m, false), Some(Action::Split(Axis::Stacked)));
    }

    #[test]
    fn cmd_letters_drive_tabs_and_splits_on_macos() {
        assert_eq!(go(ch("t"), SUPER, true), Some(Action::NewTab));
        assert_eq!(go(ch("w"), SUPER, true), Some(Action::ClosePane));
        assert_eq!(
            go(ch("d"), SUPER, true),
            Some(Action::Split(Axis::SideBySide))
        );
        assert_eq!(
            go(ch("D"), SUPER | SHIFT, true),
            Some(Action::Split(Axis::Stacked))
        );
    }

    #[test]
    fn tabs_switch_with_ctrl_tab_everywhere_and_cmd_brackets_on_macos() {
        let tab = Key::Named(NamedKey::Tab);
        for mac in [false, true] {
            assert_eq!(go(tab.clone(), CTRL, mac), Some(Action::NextTab));
            assert_eq!(
                go(tab.clone(), CTRL | SHIFT, mac),
                Some(Action::PreviousTab)
            );
        }
        // Shift turns "]" into "}" on a US layout; both must work.
        assert_eq!(go(ch("]"), SUPER | SHIFT, true), Some(Action::NextTab));
        assert_eq!(go(ch("}"), SUPER | SHIFT, true), Some(Action::NextTab));
        assert_eq!(go(ch("["), SUPER | SHIFT, true), Some(Action::PreviousTab));
        assert_eq!(go(ch("{"), SUPER | SHIFT, true), Some(Action::PreviousTab));
        assert_eq!(
            go(Key::Named(NamedKey::PageDown), CTRL, false),
            Some(Action::NextTab)
        );
        assert_eq!(
            go(Key::Named(NamedKey::PageUp), CTRL, false),
            Some(Action::PreviousTab)
        );
    }

    #[test]
    fn digits_select_a_tab_counting_from_one() {
        for n in 1..=9usize {
            let key = ch(&n.to_string());
            assert_eq!(go(key.clone(), ALT, false), Some(Action::SelectTab(n - 1)));
            assert_eq!(go(key, SUPER, true), Some(Action::SelectTab(n - 1)));
        }
        assert_eq!(go(ch("0"), ALT, false), None);
        assert_eq!(go(ch("0"), SUPER, true), None);
    }

    #[test]
    fn arrows_move_the_focus_and_resize_the_pane() {
        for d in ALL {
            assert_eq!(
                go(arrow(d), CTRL | SHIFT, false),
                Some(Action::FocusPane(d))
            );
            assert_eq!(
                go(arrow(d), CTRL | SHIFT | ALT, false),
                Some(Action::ResizePane(d))
            );
            assert_eq!(go(arrow(d), SUPER | ALT, true), Some(Action::FocusPane(d)));
            assert_eq!(
                go(arrow(d), SUPER | CTRL, true),
                Some(Action::ResizePane(d))
            );
        }
    }

    #[test]
    fn the_other_platform_bindings_do_nothing() {
        assert_eq!(
            go(ch("t"), SUPER, false),
            None,
            "Cmd is not a binding off macOS"
        );
        assert_eq!(
            go(ch("T"), CTRL | SHIFT, true),
            None,
            "Ctrl+Shift+T is for the program on macOS"
        );
        assert_eq!(
            go(ch("1"), ALT, true),
            None,
            "Alt+digit types characters on macOS"
        );
        assert_eq!(go(ch("1"), SUPER, false), None);
        assert_eq!(go(arrow(Direction::Left), SUPER | ALT, false), None);
        assert_eq!(go(arrow(Direction::Left), CTRL | SHIFT, true), None);
    }

    #[test]
    fn keys_that_are_not_shortcuts_are_left_for_the_program() {
        assert_eq!(go(ch("t"), ModifiersState::empty(), false), None);
        assert_eq!(
            go(ch("t"), CTRL, false),
            None,
            "Ctrl+T belongs to the program"
        );
        assert_eq!(go(ch("w"), CTRL, false), None);
        assert_eq!(go(ch("w"), ALT, false), None);
        assert_eq!(go(ch("d"), CTRL, false), None, "Ctrl+D is end of input");
        assert_eq!(
            go(Key::Named(NamedKey::Tab), ModifiersState::empty(), false),
            None
        );
        assert_eq!(go(Key::Named(NamedKey::Tab), SHIFT, false), None);
        assert_eq!(
            go(arrow(Direction::Left), CTRL, false),
            None,
            "Ctrl+Arrow moves by word"
        );
        assert_eq!(go(arrow(Direction::Left), ALT, false), None);
        assert_eq!(go(arrow(Direction::Left), SHIFT, false), None);
    }

    #[test]
    fn the_menu_shortcuts_stay_with_their_owner() {
        assert_eq!(go(ch("S"), CTRL | SHIFT, false), None);
        assert_eq!(go(ch("O"), CTRL | SHIFT, false), None);
    }

    #[test]
    fn altgr_is_not_a_shortcut() {
        // Windows reports AltGr as Ctrl+Alt: a digit typed that way is text.
        assert_eq!(go(ch("1"), CTRL | ALT, false), None);
        assert_eq!(go(ch("2"), CTRL | ALT | SHIFT, false), None);
    }

    #[test]
    fn copy_and_paste_use_ctrl_shift_off_mac_and_cmd_on_mac() {
        let ctrl_shift = CTRL | SHIFT;
        assert_eq!(go(ch("C"), ctrl_shift, false), Some(Action::Copy));
        assert_eq!(go(ch("V"), ctrl_shift, false), Some(Action::Paste));
        assert_eq!(go(ch("c"), SUPER, true), Some(Action::Copy));
        assert_eq!(go(ch("v"), SUPER, true), Some(Action::Paste));
        // Plain Ctrl+C and Ctrl+V still reach the program (interrupt, quote).
        assert_eq!(go(ch("c"), CTRL, false), None);
        assert_eq!(go(ch("v"), CTRL, false), None);
        assert_eq!(go(ch("c"), ModifiersState::empty(), false), None);
    }
}
