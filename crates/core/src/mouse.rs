//! Mouse reporting: which events a program asked for and how they are encoded.
//!
//! Programs turn reporting on with `CSI ? 1000/1002/1003 h` and choose the
//! encoding with `CSI ? 1006 h` (SGR). Everything here is pure, so the byte
//! sequences can be checked without a window.

/// How much the program wants to hear about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tracking {
    #[default]
    Off,
    /// Mode 1000: button presses and releases, and the wheel.
    Press,
    /// Mode 1002: also motion while a button is held.
    Drag,
    /// Mode 1003: all motion.
    Any,
}

/// The reporting modes a program has switched on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MouseModes {
    pub tracking: Tracking,
    /// Mode 1006: SGR encoding instead of the legacy X10 one.
    pub sgr: bool,
}

impl MouseModes {
    /// True when the program wants mouse events.
    pub fn active(&self) -> bool {
        self.tracking != Tracking::Off
    }

    /// Apply `CSI ? <mode> h` (`on`) or `CSI ? <mode> l`. Other modes are ignored.
    pub fn set(&mut self, mode: u32, on: bool) {
        let level = match mode {
            1000 => Tracking::Press,
            1002 => Tracking::Drag,
            1003 => Tracking::Any,
            1006 => {
                self.sgr = on;
                return;
            }
            _ => return,
        };
        if on {
            self.tracking = level;
        } else if self.tracking == level {
            self.tracking = Tracking::Off;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseKind {
    Press(Button),
    Release(Button),
    /// The pointer moved, with this button held if any.
    Motion(Option<Button>),
    WheelUp,
    WheelDown,
}

/// One mouse event at a cell, counting from 0, with the modifiers held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseEvent {
    pub kind: MouseKind,
    pub col: usize,
    pub row: usize,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// Largest 1-based coordinate the legacy encoding can carry.
const LEGACY_MAX: usize = 223;

fn button_code(button: Button) -> u32 {
    match button {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
    }
}

/// The bytes to send the program for `event`, or `None` when it did not ask
/// for this kind of event (or the legacy encoding cannot reach the cell).
pub fn encode(event: &MouseEvent, modes: &MouseModes) -> Option<Vec<u8>> {
    let (mut code, release) = match event.kind {
        MouseKind::Press(button) => (button_code(button), false),
        // The legacy encoding cannot say which button was released.
        MouseKind::Release(button) => (if modes.sgr { button_code(button) } else { 3 }, true),
        MouseKind::Motion(held) => {
            let allowed = match modes.tracking {
                Tracking::Any => true,
                Tracking::Drag => held.is_some(),
                Tracking::Press | Tracking::Off => false,
            };
            if !allowed {
                return None;
            }
            (held.map_or(3, button_code) + 32, false)
        }
        MouseKind::WheelUp => (64, false),
        MouseKind::WheelDown => (65, false),
    };
    if !modes.active() {
        return None;
    }
    if event.shift {
        code += 4;
    }
    if event.alt {
        code += 8;
    }
    if event.ctrl {
        code += 16;
    }
    let (col, row) = (event.col + 1, event.row + 1);
    if modes.sgr {
        let end = if release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{col};{row}{end}").into_bytes());
    }
    if col > LEGACY_MAX || row > LEGACY_MAX {
        return None;
    }
    // Each value is offset by 32 so it stays a printable byte.
    Some(vec![
        0x1b,
        b'[',
        b'M',
        (code + 32) as u8,
        (col + 32) as u8,
        (row + 32) as u8,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(kind: MouseKind, col: usize, row: usize) -> MouseEvent {
        MouseEvent {
            kind,
            col,
            row,
            shift: false,
            alt: false,
            ctrl: false,
        }
    }

    fn modes(tracking: Tracking, sgr: bool) -> MouseModes {
        MouseModes { tracking, sgr }
    }

    #[test]
    fn modes_follow_the_private_mode_numbers() {
        let mut m = MouseModes::default();
        assert!(!m.active());
        m.set(1000, true);
        assert_eq!(m.tracking, Tracking::Press);
        m.set(1002, true);
        assert_eq!(m.tracking, Tracking::Drag);
        m.set(1003, true);
        m.set(1006, true);
        assert_eq!(m, modes(Tracking::Any, true));
        // Turning off a level that is not the current one changes nothing.
        m.set(1000, false);
        assert_eq!(m.tracking, Tracking::Any);
        m.set(1003, false);
        m.set(1006, false);
        assert_eq!(m, MouseModes::default());
        m.set(25, true);
        assert_eq!(m, MouseModes::default());
    }

    #[test]
    fn nothing_is_reported_while_the_program_did_not_ask() {
        let press = at(MouseKind::Press(Button::Left), 0, 0);
        assert_eq!(encode(&press, &MouseModes::default()), None);
    }

    #[test]
    fn sgr_reports_one_based_cells_and_marks_releases() {
        let m = modes(Tracking::Press, true);
        let press = encode(&at(MouseKind::Press(Button::Left), 9, 4), &m).unwrap();
        assert_eq!(press, b"\x1b[<0;10;5M");
        let release = encode(&at(MouseKind::Release(Button::Left), 9, 4), &m).unwrap();
        assert_eq!(release, b"\x1b[<0;10;5m");
        let right = encode(&at(MouseKind::Press(Button::Right), 0, 0), &m).unwrap();
        assert_eq!(right, b"\x1b[<2;1;1M");
        let wheel = encode(&at(MouseKind::WheelUp, 0, 0), &m).unwrap();
        assert_eq!(wheel, b"\x1b[<64;1;1M");
        let down = encode(&at(MouseKind::WheelDown, 0, 0), &m).unwrap();
        assert_eq!(down, b"\x1b[<65;1;1M");
    }

    #[test]
    fn modifiers_add_to_the_button_code() {
        let m = modes(Tracking::Press, true);
        let mut event = at(MouseKind::Press(Button::Left), 0, 0);
        event.shift = true;
        event.alt = true;
        event.ctrl = true;
        assert_eq!(encode(&event, &m).unwrap(), b"\x1b[<28;1;1M");
    }

    #[test]
    fn legacy_encoding_offsets_by_32_and_loses_the_released_button() {
        let m = modes(Tracking::Press, false);
        let press = encode(&at(MouseKind::Press(Button::Middle), 0, 0), &m).unwrap();
        assert_eq!(press, vec![0x1b, b'[', b'M', 32 + 1, 32 + 1, 32 + 1]);
        let release = encode(&at(MouseKind::Release(Button::Middle), 1, 2), &m).unwrap();
        assert_eq!(release, vec![0x1b, b'[', b'M', 32 + 3, 32 + 2, 32 + 3]);
    }

    #[test]
    fn legacy_encoding_cannot_reach_past_column_223() {
        let m = modes(Tracking::Press, false);
        assert!(encode(&at(MouseKind::Press(Button::Left), 222, 0), &m).is_some());
        assert_eq!(
            encode(&at(MouseKind::Press(Button::Left), 223, 0), &m),
            None
        );
        // SGR has no such limit.
        let sgr = modes(Tracking::Press, true);
        assert!(encode(&at(MouseKind::Press(Button::Left), 500, 0), &sgr).is_some());
    }

    #[test]
    fn motion_depends_on_the_tracking_level() {
        let held = at(MouseKind::Motion(Some(Button::Left)), 2, 3);
        let free = at(MouseKind::Motion(None), 2, 3);
        assert_eq!(encode(&held, &modes(Tracking::Press, true)), None);
        assert_eq!(
            encode(&held, &modes(Tracking::Drag, true)).unwrap(),
            b"\x1b[<32;3;4M"
        );
        assert_eq!(encode(&free, &modes(Tracking::Drag, true)), None);
        assert_eq!(
            encode(&free, &modes(Tracking::Any, true)).unwrap(),
            b"\x1b[<35;3;4M"
        );
    }

    #[test]
    fn turning_sgr_off_goes_back_to_the_legacy_encoding() {
        let mut m = MouseModes::default();
        m.set(1000, true);
        m.set(1006, true);
        let press = at(MouseKind::Press(Button::Left), 0, 0);
        assert_eq!(encode(&press, &m).unwrap(), b"\x1b[<0;1;1M");
        m.set(1006, false);
        assert_eq!(
            encode(&press, &m).unwrap(),
            vec![0x1b, b'[', b'M', 32, 33, 33]
        );
    }
}
