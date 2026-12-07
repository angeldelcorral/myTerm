//! The system clipboard, and how pasted text is turned into terminal input.

/// A lazily opened handle to the system clipboard. Opening it on first use keeps
/// startup free of display-server work, and keeping it afterwards matters on
/// Linux, where the owner of the contents has to stay alive to serve them.
#[derive(Default)]
pub struct Clipboard {
    inner: Option<arboard::Clipboard>,
}

impl Clipboard {
    fn open(&mut self) -> Result<&mut arboard::Clipboard, String> {
        if self.inner.is_none() {
            self.inner = Some(arboard::Clipboard::new().map_err(|err| err.to_string())?);
        }
        Ok(self.inner.as_mut().expect("opened above"))
    }

    pub fn set_text(&mut self, text: &str) -> Result<(), String> {
        self.open()?
            .set_text(text.to_string())
            .map_err(|err| err.to_string())
    }

    pub fn get_text(&mut self) -> Result<String, String> {
        self.open()?.get_text().map_err(|err| err.to_string())
    }
}

/// The bytes that type `text` into a terminal.
///
/// Line breaks become carriage returns, as when pressing Enter. Other control
/// characters (including Escape) are dropped: pasted text must never be able to
/// send the terminal or the program its own commands.
pub fn paste_bytes(text: &str) -> Vec<u8> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\r');
            }
            '\n' => out.push('\r'),
            '\t' => out.push('\t'),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.into_bytes()
}

/// Wrap a paste for a program that asked for bracketed paste (mode 2004), so it
/// can tell typed text from pasted text. `paste_bytes` already removed Escape,
/// so the text cannot contain the closing marker.
pub fn bracket(bytes: Vec<u8>, bracketed: bool) -> Vec<u8> {
    if !bracketed {
        return bytes;
    }
    let mut out = b"\x1b[200~".to_vec();
    out.extend(bytes);
    out.extend_from_slice(b"\x1b[201~");
    out
}

#[cfg(test)]
mod tests {
    use super::{bracket, paste_bytes};

    #[test]
    fn bracketed_paste_wraps_only_when_asked() {
        assert_eq!(bracket(b"ls\r".to_vec(), false), b"ls\r");
        assert_eq!(bracket(b"ls\r".to_vec(), true), b"\x1b[200~ls\r\x1b[201~");
    }

    #[test]
    fn pasted_text_cannot_close_the_bracket_early() {
        let wrapped = bracket(paste_bytes("a\x1b[201~b"), true);
        assert_eq!(wrapped, b"\x1b[200~a[201~b\x1b[201~");
        assert_eq!(wrapped.windows(6).filter(|w| *w == b"\x1b[201~").count(), 1);
    }

    #[test]
    fn line_breaks_become_enter() {
        assert_eq!(paste_bytes("a\nb\r\nc\rd"), b"a\rb\rc\rd");
    }

    #[test]
    fn control_characters_are_dropped_but_tabs_and_unicode_stay() {
        assert_eq!(paste_bytes("x\x1b[201~y\x07\x7f\tz"), b"x[201~y\tz");
        assert_eq!(
            paste_bytes("caf\u{e9} \u{1f600}"),
            "caf\u{e9} \u{1f600}".as_bytes()
        );
    }

    #[test]
    fn empty_text_pastes_nothing() {
        assert!(paste_bytes("").is_empty());
    }
}
