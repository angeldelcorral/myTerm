//! Translation of key presses into the byte sequences a terminal program expects.

use winit::keyboard::{Key, ModifiersState, NamedKey};

/// xterm modifier parameter: 1 + shift(1) + alt(2) + ctrl(4).
fn modifier_param(mods: ModifiersState) -> u8 {
    1 + u8::from(mods.shift_key()) + 2 * u8::from(mods.alt_key()) + 4 * u8::from(mods.control_key())
}

/// `ESC [ <number> ~`-style key, with the modifier parameter when needed.
fn tilde(number: u8, mods: ModifiersState) -> Vec<u8> {
    match modifier_param(mods) {
        1 => format!("\x1b[{number}~"),
        m => format!("\x1b[{number};{m}~"),
    }
    .into_bytes()
}

/// `ESC [ <letter>` key (arrows, Home, End), with modifiers as `ESC [ 1 ; m <letter>`.
fn csi_letter(letter: char, mods: ModifiersState) -> Vec<u8> {
    match modifier_param(mods) {
        1 => format!("\x1b[{letter}"),
        m => format!("\x1b[1;{m}{letter}"),
    }
    .into_bytes()
}

/// Arrows, Home and End: `ESC [ x`, or `ESC O x` in application cursor mode when
/// no modifier is held (modified keys keep the `ESC [ 1 ; m x` form).
fn cursor_letter(letter: char, mods: ModifiersState, application: bool) -> Vec<u8> {
    if application && modifier_param(mods) == 1 {
        format!("\x1bO{letter}").into_bytes()
    } else {
        csi_letter(letter, mods)
    }
}

/// F1-F4 use `ESC O <letter>` unmodified and `ESC [ 1 ; m <letter>` otherwise.
fn ss3_letter(letter: char, mods: ModifiersState) -> Vec<u8> {
    match modifier_param(mods) {
        1 => format!("\x1bO{letter}"),
        m => format!("\x1b[1;{m}{letter}"),
    }
    .into_bytes()
}

fn named_key(key: NamedKey, mods: ModifiersState, app: bool) -> Option<Vec<u8>> {
    Some(match key {
        // Shift+Enter sends ESC CR (the same as Alt+Enter) so programs such as
        // chat prompts and editors can tell it from a plain Enter and insert a newline.
        NamedKey::Enter if mods.shift_key() => b"\x1b\r".to_vec(),
        NamedKey::Enter => b"\r".to_vec(),
        NamedKey::Backspace => b"\x7f".to_vec(),
        NamedKey::Tab if mods.shift_key() => b"\x1b[Z".to_vec(),
        NamedKey::Tab => b"\t".to_vec(),
        NamedKey::Escape => b"\x1b".to_vec(),
        NamedKey::Space if mods.control_key() => vec![0],
        NamedKey::Space => b" ".to_vec(),
        NamedKey::ArrowUp => cursor_letter('A', mods, app),
        NamedKey::ArrowDown => cursor_letter('B', mods, app),
        NamedKey::ArrowRight => cursor_letter('C', mods, app),
        NamedKey::ArrowLeft => cursor_letter('D', mods, app),
        NamedKey::Home => cursor_letter('H', mods, app),
        NamedKey::End => cursor_letter('F', mods, app),
        NamedKey::Insert => tilde(2, mods),
        NamedKey::Delete => tilde(3, mods),
        NamedKey::PageUp => tilde(5, mods),
        NamedKey::PageDown => tilde(6, mods),
        NamedKey::F1 => ss3_letter('P', mods),
        NamedKey::F2 => ss3_letter('Q', mods),
        NamedKey::F3 => ss3_letter('R', mods),
        NamedKey::F4 => ss3_letter('S', mods),
        NamedKey::F5 => tilde(15, mods),
        NamedKey::F6 => tilde(17, mods),
        NamedKey::F7 => tilde(18, mods),
        NamedKey::F8 => tilde(19, mods),
        NamedKey::F9 => tilde(20, mods),
        NamedKey::F10 => tilde(21, mods),
        NamedKey::F11 => tilde(23, mods),
        NamedKey::F12 => tilde(24, mods),
        _ => return None,
    })
}

pub fn control_code(ch: char) -> Option<u8> {
    match ch {
        'a'..='z' => Some(ch as u8 - b'a' + 1),
        'A'..='Z' => Some(ch as u8 - b'A' + 1),
        '[' => Some(0x1b),
        '\\' => Some(0x1c),
        ']' => Some(0x1d),
        '^' => Some(0x1e),
        '_' => Some(0x1f),
        '@' | ' ' => Some(0x00),
        _ => None,
    }
}

/// Bytes to send to the child for a key press, or `None` when the key has no
/// terminal encoding. `text` is the text the key produced, if any, and
/// `app_cursor` is the program's application cursor keys mode.
pub fn encode(
    key: &Key,
    text: Option<&str>,
    mods: ModifiersState,
    app_cursor: bool,
) -> Option<Vec<u8>> {
    match key {
        Key::Named(named) => {
            named_key(*named, mods, app_cursor).or_else(|| text.map(|t| t.as_bytes().to_vec()))
        }
        Key::Character(chars) => {
            let first = chars.chars().next()?;
            // Windows reports AltGr as Ctrl+Alt: text such as "@" or "\\" must be
            // typed, not turned into a control code. Letters keep Ctrl+Alt meaning.
            if mods.control_key() && mods.alt_key() && !first.is_ascii_alphanumeric() {
                if let Some(text) = text.filter(|t| t.chars().all(|c| !c.is_control())) {
                    return Some(text.as_bytes().to_vec());
                }
            }
            if mods.control_key() {
                let code = control_code(first)?;
                return Some(if mods.alt_key() {
                    vec![0x1b, code]
                } else {
                    vec![code]
                });
            }
            let text = text.unwrap_or(chars.as_str());
            if mods.alt_key() {
                let mut out = vec![0x1b];
                out.extend_from_slice(text.as_bytes());
                return Some(out);
            }
            Some(text.as_bytes().to_vec())
        }
        _ => text.map(|t| t.as_bytes().to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: ModifiersState = ModifiersState::empty();

    fn named(key: NamedKey, mods: ModifiersState) -> Option<Vec<u8>> {
        encode(&Key::Named(key), None, mods, false)
    }

    fn ch(c: &str, mods: ModifiersState) -> Option<Vec<u8>> {
        encode(&Key::Character(c.into()), Some(c), mods, false)
    }

    #[test]
    fn plain_keys_keep_their_existing_encoding() {
        assert_eq!(named(NamedKey::Enter, NONE), Some(b"\r".to_vec()));
        assert_eq!(named(NamedKey::Backspace, NONE), Some(b"\x7f".to_vec()));
        assert_eq!(named(NamedKey::ArrowUp, NONE), Some(b"\x1b[A".to_vec()));
        assert_eq!(named(NamedKey::Delete, NONE), Some(b"\x1b[3~".to_vec()));
        assert_eq!(ch("a", NONE), Some(b"a".to_vec()));
    }

    #[test]
    fn ctrl_letters_become_control_codes() {
        assert_eq!(ch("c", ModifiersState::CONTROL), Some(vec![3]));
    }

    #[test]
    fn ctrl_and_shift_arrows_carry_the_xterm_modifier() {
        assert_eq!(
            named(NamedKey::ArrowRight, ModifiersState::CONTROL),
            Some(b"\x1b[1;5C".to_vec())
        );
        assert_eq!(
            named(NamedKey::ArrowLeft, ModifiersState::SHIFT),
            Some(b"\x1b[1;2D".to_vec())
        );
        assert_eq!(
            named(NamedKey::ArrowUp, ModifiersState::ALT),
            Some(b"\x1b[1;3A".to_vec())
        );
        assert_eq!(
            named(NamedKey::Delete, ModifiersState::CONTROL),
            Some(b"\x1b[3;5~".to_vec())
        );
    }

    #[test]
    fn alt_prefixes_text_with_escape() {
        assert_eq!(ch("b", ModifiersState::ALT), Some(b"\x1bb".to_vec()));
    }

    #[test]
    fn shift_tab_sends_back_tab() {
        assert_eq!(
            named(NamedKey::Tab, ModifiersState::SHIFT),
            Some(b"\x1b[Z".to_vec())
        );
    }

    #[test]
    fn shift_enter_sends_escape_then_return() {
        assert_eq!(
            named(NamedKey::Enter, ModifiersState::SHIFT),
            Some(b"\x1b\r".to_vec())
        );
        assert_eq!(named(NamedKey::Enter, NONE), Some(b"\r".to_vec()));
    }

    #[test]
    fn function_keys_use_xterm_sequences() {
        assert_eq!(named(NamedKey::F1, NONE), Some(b"\x1bOP".to_vec()));
        assert_eq!(named(NamedKey::F4, NONE), Some(b"\x1bOS".to_vec()));
        assert_eq!(named(NamedKey::F5, NONE), Some(b"\x1b[15~".to_vec()));
        assert_eq!(named(NamedKey::F12, NONE), Some(b"\x1b[24~".to_vec()));
        assert_eq!(
            named(NamedKey::F5, ModifiersState::CONTROL),
            Some(b"\x1b[15;5~".to_vec())
        );
    }

    #[test]
    fn altgr_text_is_typed_not_turned_into_a_control_code() {
        // Windows reports AltGr as Ctrl+Alt; "@" on a Spanish layout must stay "@".
        let mods = ModifiersState::CONTROL | ModifiersState::ALT;
        assert_eq!(ch("@", mods), Some(b"@".to_vec()));
    }

    #[test]
    fn application_cursor_mode_changes_unmodified_cursor_keys_only() {
        let app = |key: NamedKey, mods| encode(&Key::Named(key), None, mods, true);
        assert_eq!(app(NamedKey::ArrowUp, NONE).unwrap(), b"\x1bOA");
        assert_eq!(app(NamedKey::ArrowLeft, NONE).unwrap(), b"\x1bOD");
        assert_eq!(app(NamedKey::Home, NONE).unwrap(), b"\x1bOH");
        assert_eq!(app(NamedKey::End, NONE).unwrap(), b"\x1bOF");
        // Modified keys, and keys that are not cursor keys, are as before.
        assert_eq!(
            app(NamedKey::ArrowUp, ModifiersState::CONTROL).unwrap(),
            b"\x1b[1;5A"
        );
        assert_eq!(app(NamedKey::PageUp, NONE).unwrap(), b"\x1b[5~");
        assert_eq!(app(NamedKey::Enter, NONE).unwrap(), b"\r");
        // And with the mode off the arrows are what they always were.
        assert_eq!(named(NamedKey::ArrowUp, NONE).unwrap(), b"\x1b[A");
    }
}
