//! Terminal modes a program switches with `CSI ? <mode> h` and `l`, other than
//! the mouse ones (see [`crate::mouse`]) and the screen switch.

/// What the running program asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermModes {
    /// Mode 2004: a paste is wrapped in `ESC[200~` and `ESC[201~`.
    pub bracketed_paste: bool,
    /// Mode 1 (DECCKM): arrows, Home and End send `ESC O x` instead of `ESC [ x`.
    pub app_cursor_keys: bool,
    /// Mode 25 (DECTCEM): the cursor is drawn.
    pub cursor_visible: bool,
}

impl Default for TermModes {
    fn default() -> Self {
        Self {
            bracketed_paste: false,
            app_cursor_keys: false,
            cursor_visible: true,
        }
    }
}

impl TermModes {
    /// Apply one mode. Returns false when `mode` is not one of these.
    pub fn set(&mut self, mode: u32, on: bool) -> bool {
        match mode {
            1 => self.app_cursor_keys = on,
            25 => self.cursor_visible = on,
            2004 => self.bracketed_paste = on,
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_is_visible_until_hidden() {
        let m = TermModes::default();
        assert!(m.cursor_visible && !m.bracketed_paste && !m.app_cursor_keys);
    }

    #[test]
    fn each_mode_turns_on_and_off_and_others_are_reported() {
        let mut m = TermModes::default();
        assert!(m.set(2004, true) && m.set(1, true) && m.set(25, false));
        assert!(m.bracketed_paste && m.app_cursor_keys && !m.cursor_visible);
        assert!(m.set(2004, false) && m.set(1, false) && m.set(25, true));
        assert_eq!(m, TermModes::default());
        assert!(!m.set(1000, true));
    }
}
