//! Cell types: colors, text attributes and a single screen cell.

/// A terminal color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Color {
    /// The terminal's default foreground or background.
    #[default]
    Default,
    /// An entry in the 256-color palette.
    Indexed(u8),
    /// A 24-bit true color.
    Rgb(u8, u8, u8),
}

/// Text attributes applied to a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Attrs {
    pub fg: Color,
    pub bg: Color,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub blink: bool,
    pub reverse: bool,
    /// Part of the mouse selection; set only on views, never by the parser.
    pub selected: bool,
    pub hidden: bool,
    pub strikethrough: bool,
}

/// A single character cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub attrs: Attrs,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            attrs: Attrs::default(),
        }
    }
}

impl Cell {
    /// Create a cell with the given character and attributes.
    pub fn new(ch: char, attrs: Attrs) -> Self {
        Self { ch, attrs }
    }

    /// True when the cell holds a plain space with default attributes.
    pub fn is_blank(&self) -> bool {
        self.ch == ' ' && self.attrs == Attrs::default()
    }
}
