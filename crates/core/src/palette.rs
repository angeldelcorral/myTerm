//! The terminal's colors as the settings window edits them: which colors
//! there are, how a typed value is checked, and the presets.

use crate::config::ThemeConfig;

/// One editable color of `[theme]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeKey {
    Foreground,
    Background,
    Cursor,
    SelectionBackground,
    SelectionForeground,
}

impl ThemeKey {
    /// Every color, in the order the window lists them.
    pub const ALL: [ThemeKey; 5] = [
        ThemeKey::Foreground,
        ThemeKey::Background,
        ThemeKey::Cursor,
        ThemeKey::SelectionBackground,
        ThemeKey::SelectionForeground,
    ];

    /// The key's name in `config.toml`.
    pub fn toml_key(self) -> &'static str {
        match self {
            ThemeKey::Foreground => "foreground",
            ThemeKey::Background => "background",
            ThemeKey::Cursor => "cursor",
            ThemeKey::SelectionBackground => "selection_background",
            ThemeKey::SelectionForeground => "selection_foreground",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeKey::Foreground => "Text",
            ThemeKey::Background => "Background",
            ThemeKey::Cursor => "Cursor",
            ThemeKey::SelectionBackground => "Selection fill",
            ThemeKey::SelectionForeground => "Selection text",
        }
    }

    /// Only the selection text may be empty (black or white, by contrast).
    pub fn may_be_empty(self) -> bool {
        self == ThemeKey::SelectionForeground
    }
}

impl ThemeConfig {
    pub fn get(&self, key: ThemeKey) -> &str {
        match key {
            ThemeKey::Foreground => &self.foreground,
            ThemeKey::Background => &self.background,
            ThemeKey::Cursor => &self.cursor,
            ThemeKey::SelectionBackground => &self.selection_background,
            ThemeKey::SelectionForeground => &self.selection_foreground,
        }
    }

    pub fn set(&mut self, key: ThemeKey, value: String) {
        match key {
            ThemeKey::Foreground => self.foreground = value,
            ThemeKey::Background => self.background = value,
            ThemeKey::Cursor => self.cursor = value,
            ThemeKey::SelectionBackground => self.selection_background = value,
            ThemeKey::SelectionForeground => self.selection_foreground = value,
        }
    }
}

/// A typed color as `#rrggbb` in lowercase, or `None` when it is not one.
/// The `#` may be left out.
pub fn normalize_hex(text: &str) -> Option<String> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(format!("#{}", hex.to_ascii_lowercase()))
    } else {
        None
    }
}

/// `#rrggbb` as its channels.
pub fn parse_hex(text: &str) -> Option<(u8, u8, u8)> {
    let hex = normalize_hex(text)?;
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some((channel(1)?, channel(3)?, channel(5)?))
}

/// A named set of colors. An empty selection text means automatic contrast.
pub struct Preset {
    pub name: &'static str,
    pub foreground: &'static str,
    pub background: &'static str,
    pub cursor: &'static str,
    pub selection_background: &'static str,
    pub selection_foreground: &'static str,
}

impl Preset {
    pub fn color(&self, key: ThemeKey) -> &'static str {
        match key {
            ThemeKey::Foreground => self.foreground,
            ThemeKey::Background => self.background,
            ThemeKey::Cursor => self.cursor,
            ThemeKey::SelectionBackground => self.selection_background,
            ThemeKey::SelectionForeground => self.selection_foreground,
        }
    }
}

macro_rules! preset {
    ($name:expr, $fg:expr, $bg:expr, $cursor:expr, $sel:expr) => {
        Preset {
            name: $name,
            foreground: $fg,
            background: $bg,
            cursor: $cursor,
            selection_background: $sel,
            selection_foreground: "",
        }
    };
}

/// The presets, the first being the built-in default.
pub const PRESETS: [Preset; 8] = [
    preset!("Default", "#d8dee9", "#1e1e2e", "#f5e0dc", "#89b4fa"),
    preset!("Dracula", "#f8f8f2", "#282a36", "#f8f8f2", "#bd93f9"),
    preset!("Nord", "#d8dee9", "#2e3440", "#d8dee9", "#88c0d0"),
    preset!("Tokyo Night", "#c0caf5", "#1a1b26", "#c0caf5", "#7aa2f7"),
    preset!("Gruvbox Dark", "#ebdbb2", "#282828", "#ebdbb2", "#83a598"),
    preset!("Solarized Dark", "#839496", "#002b36", "#93a1a1", "#268bd2"),
    preset!("Matrix", "#00ff41", "#0d0208", "#00ff41", "#008f11"),
    preset!("Light", "#383a42", "#fafafa", "#526fff", "#4078f2"),
];

/// The preset whose colors are exactly `theme`'s, if any.
pub fn preset_of(theme: &ThemeConfig) -> Option<usize> {
    PRESETS.iter().position(|preset| {
        ThemeKey::ALL
            .iter()
            .all(|key| theme.get(*key).eq_ignore_ascii_case(preset.color(*key)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_is_checked_and_written_the_same_way_every_time() {
        assert_eq!(normalize_hex(" #89B4FA "), Some("#89b4fa".into()));
        assert_eq!(normalize_hex("89b4fa"), Some("#89b4fa".into()));
        for bad in ["", "#89b4f", "#89b4fag", "red", "#89b4fa00"] {
            assert_eq!(normalize_hex(bad), None, "{bad:?}");
        }
        assert_eq!(parse_hex("#0a0b0c"), Some((10, 11, 12)));
    }

    #[test]
    fn the_first_preset_is_what_a_fresh_config_has() {
        assert_eq!(preset_of(&ThemeConfig::default()), Some(0));
    }

    #[test]
    fn every_preset_color_is_valid_and_a_changed_color_is_no_preset() {
        for preset in &PRESETS {
            for key in ThemeKey::ALL {
                let value = preset.color(key);
                assert!(
                    (key.may_be_empty() && value.is_empty()) || normalize_hex(value).is_some(),
                    "{} {:?}",
                    preset.name,
                    key
                );
            }
        }
        let mut theme = ThemeConfig::default();
        theme.set(ThemeKey::Cursor, "#000000".into());
        assert_eq!(preset_of(&theme), None);
    }
}
