//! Keyboard shortcuts as data.
//!
//! Every shortcut myTerm owns is a [`Command`] bound to one or more
//! [`Chord`]s. The defaults live here; `[keys]` in `config.toml` replaces the
//! chords of any command. Building a [`Keymap`] never fails: a bad entry is
//! reported as a [`Problem`] and the command keeps what it had, so a typo in
//! the file cannot leave you without a shortcut. `myterm --shortcuts` prints
//! the result and the problems.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::layout::Direction;

/// Something a shortcut can ask myTerm to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    NewTab,
    ClosePane,
    NextTab,
    PreviousTab,
    SplitSideBySide,
    SplitStacked,
    /// Turn the split holding the focused pane from side by side to stacked, or back.
    ToggleSplit,
    Focus(Direction),
    Resize(Direction),
    Copy,
    Paste,
    /// Type in every pane of the active tab, or stop doing so.
    Broadcast,
    Settings,
    ShellPicker,
    SetupMenu,
    CheckUpdates,
    Help,
}

use Direction::{Down, Left, Right, Up};

impl Command {
    /// Every command, in the order they are listed.
    pub const ALL: [Command; 23] = [
        Command::NewTab,
        Command::ClosePane,
        Command::NextTab,
        Command::PreviousTab,
        Command::SplitSideBySide,
        Command::SplitStacked,
        Command::ToggleSplit,
        Command::Focus(Left),
        Command::Focus(Right),
        Command::Focus(Up),
        Command::Focus(Down),
        Command::Resize(Left),
        Command::Resize(Right),
        Command::Resize(Up),
        Command::Resize(Down),
        Command::Copy,
        Command::Paste,
        Command::Broadcast,
        Command::Settings,
        Command::ShellPicker,
        Command::SetupMenu,
        Command::CheckUpdates,
        Command::Help,
    ];

    /// The name used in `config.toml`.
    pub fn name(self) -> &'static str {
        match self {
            Command::NewTab => "new-tab",
            Command::ClosePane => "close-pane",
            Command::NextTab => "next-tab",
            Command::PreviousTab => "previous-tab",
            Command::SplitSideBySide => "split-side-by-side",
            Command::SplitStacked => "split-stacked",
            Command::ToggleSplit => "toggle-split",
            Command::Focus(Left) => "focus-left",
            Command::Focus(Right) => "focus-right",
            Command::Focus(Up) => "focus-up",
            Command::Focus(Down) => "focus-down",
            Command::Resize(Left) => "resize-left",
            Command::Resize(Right) => "resize-right",
            Command::Resize(Up) => "resize-up",
            Command::Resize(Down) => "resize-down",
            Command::Copy => "copy",
            Command::Paste => "paste",
            Command::Broadcast => "broadcast",
            Command::Settings => "settings",
            Command::ShellPicker => "shell-picker",
            Command::SetupMenu => "setup-menu",
            Command::CheckUpdates => "check-updates",
            Command::Help => "help",
        }
    }

    /// A short description for the help screen and `--shortcuts`.
    pub fn describe(self) -> &'static str {
        match self {
            Command::NewTab => "New tab",
            Command::ClosePane => "Close pane (the last pane closes the tab)",
            Command::NextTab => "Next tab",
            Command::PreviousTab => "Previous tab",
            Command::SplitSideBySide => "Split side by side",
            Command::SplitStacked => "Split stacked",
            Command::ToggleSplit => "Turn the split of the focused pane (side by side / stacked)",
            Command::Focus(Left) => "Focus the pane on the left",
            Command::Focus(Right) => "Focus the pane on the right",
            Command::Focus(Up) => "Focus the pane above",
            Command::Focus(Down) => "Focus the pane below",
            Command::Resize(Left) => "Resize the focused pane to the left",
            Command::Resize(Right) => "Resize the focused pane to the right",
            Command::Resize(Up) => "Resize the focused pane upwards",
            Command::Resize(Down) => "Resize the focused pane downwards",
            Command::Copy => "Copy the selection",
            Command::Paste => "Paste",
            Command::Broadcast => "Type in every pane of the tab (toggle)",
            Command::Settings => "Settings (font, shell, themes, updates)",
            Command::ShellPicker => "Choose your shell",
            Command::SetupMenu => "Set up shell tools (oh-my-zsh, oh-my-posh...)",
            Command::CheckUpdates => "Check for updates",
            Command::Help => "This help",
        }
    }

    /// Whether the command opens a screen, as opposed to acting on tabs and panes.
    pub fn is_screen(self) -> bool {
        matches!(
            self,
            Command::Settings
                | Command::ShellPicker
                | Command::SetupMenu
                | Command::CheckUpdates
                | Command::Help
        )
    }

    pub fn from_name(name: &str) -> Option<Command> {
        Command::ALL.into_iter().find(|c| c.name() == name)
    }
}

/// The key of a chord, apart from the modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// A character, lowercased: `t`, `,`, `]`.
    Char(char),
    Tab,
    PageUp,
    PageDown,
    Arrow(Direction),
    /// A function key, `F(1)` to `F(12)`.
    F(u8),
}

/// A key with its modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Cmd on macOS, the Windows or Super key elsewhere.
    pub sup: bool,
    pub key: Key,
}

/// The character a shifted symbol is on the unshifted key, so a chord is the
/// same whether the keyboard reports `}` or `Shift+]`.
fn unshifted(c: char) -> char {
    match c {
        '{' => '[',
        '}' => ']',
        '<' => ',',
        '>' => '.',
        '?' => '/',
        ':' => ';',
        '"' => '\'',
        '|' => '\\',
        '+' => '=',
        '_' => '-',
        '~' => '`',
        other => other,
    }
}

impl Chord {
    /// The chord of a key press. `key` is lowercased and, when Shift is held,
    /// a shifted symbol is taken back to its unshifted key.
    pub fn of_press(ctrl: bool, shift: bool, alt: bool, sup: bool, key: Key) -> Chord {
        let key = match key {
            Key::Char(c) => {
                let c = c.to_ascii_lowercase();
                Key::Char(if shift { unshifted(c) } else { c })
            }
            other => other,
        };
        Chord {
            ctrl,
            shift,
            alt,
            sup,
            key,
        }
    }

    /// Parse `Ctrl+Shift+T`, `cmd+alt+left`, `F1`, `Ctrl+,`. Modifiers may come
    /// in any order and any case. A chord needs Ctrl, Alt or Cmd, or must be a
    /// function key: a bare letter would stop you typing it.
    pub fn parse(text: &str) -> Result<Chord, String> {
        let text = text.trim();
        let (modifiers, key) = if text == "+" {
            ("", "+")
        } else if let Some(front) = text.strip_suffix("++") {
            (front, "+")
        } else {
            text.rsplit_once('+').unwrap_or(("", text))
        };
        let key = parse_key(key.trim())?;
        let mut chord = Chord {
            ctrl: false,
            shift: false,
            alt: false,
            sup: false,
            key,
        };
        if !modifiers.trim().is_empty() {
            for name in modifiers.split('+') {
                match name.trim().to_ascii_lowercase().as_str() {
                    "ctrl" | "control" => chord.ctrl = true,
                    "shift" => chord.shift = true,
                    "alt" | "option" | "opt" => chord.alt = true,
                    "cmd" | "command" | "super" | "win" | "meta" => chord.sup = true,
                    "" => return Err("empty modifier".to_string()),
                    other => return Err(format!("unknown modifier `{other}`")),
                }
            }
        }
        if !(chord.ctrl || chord.alt || chord.sup || matches!(chord.key, Key::F(_))) {
            return Err(
                "needs Ctrl, Alt or Cmd (or be an F key), or it would stop you typing".to_string(),
            );
        }
        // A symbol typed with Shift is the same chord with the unshifted key.
        if let Key::Char(c) = chord.key {
            let c = c.to_ascii_lowercase();
            if unshifted(c) != c {
                chord.shift = true;
            }
            chord.key = Key::Char(unshifted(c));
        }
        Ok(chord)
    }

    /// The chord as written for people: `Ctrl+Shift+T`. `mac` names the Super
    /// key `Cmd`, otherwise `Super`.
    pub fn display(&self, mac: bool) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.sup {
            parts.push(if mac { "Cmd" } else { "Super" }.to_string());
        }
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        parts.push(match self.key {
            Key::Char(c) => c.to_uppercase().collect(),
            Key::Tab => "Tab".to_string(),
            Key::PageUp => "PageUp".to_string(),
            Key::PageDown => "PageDown".to_string(),
            Key::Arrow(Left) => "Left".to_string(),
            Key::Arrow(Right) => "Right".to_string(),
            Key::Arrow(Up) => "Up".to_string(),
            Key::Arrow(Down) => "Down".to_string(),
            Key::F(n) => format!("F{n}"),
        });
        parts.join("+")
    }
}

fn parse_key(text: &str) -> Result<Key, String> {
    let lower = text.to_ascii_lowercase();
    match lower.as_str() {
        "" => return Err("missing key".to_string()),
        "tab" => return Ok(Key::Tab),
        "pageup" | "pgup" => return Ok(Key::PageUp),
        "pagedown" | "pgdn" => return Ok(Key::PageDown),
        "left" => return Ok(Key::Arrow(Left)),
        "right" => return Ok(Key::Arrow(Right)),
        "up" => return Ok(Key::Arrow(Up)),
        "down" => return Ok(Key::Arrow(Down)),
        "plus" => return Ok(Key::Char('+')),
        "comma" => return Ok(Key::Char(',')),
        _ => {}
    }
    if let Some(number) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        return if (1..=12).contains(&number) {
            Ok(Key::F(number))
        } else {
            Err(format!("`{text}` is not a function key between F1 and F12"))
        };
    }
    let mut chars = lower.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if !c.is_control() && c != ' ' => Ok(Key::Char(c)),
        _ => Err(format!("unknown key `{text}`")),
    }
}

/// What `[keys]` holds for one command: a chord, a list of them, or `"none"`
/// (or an empty list) to leave the command without a shortcut.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum KeyBinding {
    One(String),
    Many(Vec<String>),
}

impl KeyBinding {
    fn texts(&self) -> Vec<&str> {
        match self {
            KeyBinding::One(text) if text.trim().eq_ignore_ascii_case("none") => Vec::new(),
            KeyBinding::One(text) => vec![text.as_str()],
            KeyBinding::Many(list) => list.iter().map(String::as_str).collect(),
        }
    }
}

/// Something in `[keys]` that could not be used as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// `[keys]` names a command that does not exist.
    UnknownCommand(String),
    /// A chord that does not parse; it is ignored.
    BadChord {
        command: &'static str,
        text: String,
        reason: String,
    },
    /// Every chord given for a command was bad, so it keeps its defaults.
    KeptDefaults { command: &'static str },
    /// Two commands wanted the same chord; `winner` has it and `loser` lost it.
    Taken {
        chord: String,
        winner: &'static str,
        loser: &'static str,
    },
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::UnknownCommand(name) => write!(f, "[keys] `{name}` is not a command"),
            Problem::BadChord {
                command,
                text,
                reason,
            } => write!(f, "[keys] {command}: \"{text}\" ignored: {reason}"),
            Problem::KeptDefaults { command } => {
                write!(f, "[keys] {command}: no usable chord, the default stays")
            }
            Problem::Taken {
                chord,
                winner,
                loser,
            } => write!(
                f,
                "{chord} is bound to both {winner} and {loser}: {winner} keeps it"
            ),
        }
    }
}

#[derive(Debug, Clone)]
struct Entry {
    command: Command,
    chords: Vec<Chord>,
    custom: bool,
}

/// The chords bound to each command.
#[derive(Debug, Clone)]
pub struct Keymap {
    mac: bool,
    entries: Vec<Entry>,
}

/// The built-in chords of `command`, as written in `config.toml`.
fn default_texts(command: Command, mac: bool) -> &'static [&'static str] {
    macro_rules! pick {
        ($other:expr, $apple:expr) => {
            if mac {
                $apple
            } else {
                $other
            }
        };
    }
    match command {
        Command::NewTab => pick!(&["Ctrl+Shift+T"], &["Cmd+T"]),
        Command::ClosePane => pick!(&["Ctrl+Shift+W"], &["Cmd+W"]),
        Command::NextTab => pick!(&["Ctrl+Tab", "Ctrl+PageDown"], &["Ctrl+Tab", "Cmd+Shift+]"]),
        Command::PreviousTab => pick!(
            &["Ctrl+Shift+Tab", "Ctrl+PageUp"],
            &["Ctrl+Shift+Tab", "Cmd+Shift+["]
        ),
        Command::SplitSideBySide => pick!(&["Ctrl+Shift+D"], &["Cmd+D"]),
        Command::SplitStacked => pick!(&["Ctrl+Shift+E"], &["Cmd+Shift+D"]),
        Command::ToggleSplit => pick!(&["Ctrl+Shift+R"], &["Cmd+Shift+R"]),
        Command::Focus(Left) => pick!(&["Ctrl+Shift+Left"], &["Cmd+Alt+Left"]),
        Command::Focus(Right) => pick!(&["Ctrl+Shift+Right"], &["Cmd+Alt+Right"]),
        Command::Focus(Up) => pick!(&["Ctrl+Shift+Up"], &["Cmd+Alt+Up"]),
        Command::Focus(Down) => pick!(&["Ctrl+Shift+Down"], &["Cmd+Alt+Down"]),
        Command::Resize(Left) => pick!(&["Ctrl+Shift+Alt+Left"], &["Cmd+Ctrl+Left"]),
        Command::Resize(Right) => pick!(&["Ctrl+Shift+Alt+Right"], &["Cmd+Ctrl+Right"]),
        Command::Resize(Up) => pick!(&["Ctrl+Shift+Alt+Up"], &["Cmd+Ctrl+Up"]),
        Command::Resize(Down) => pick!(&["Ctrl+Shift+Alt+Down"], &["Cmd+Ctrl+Down"]),
        Command::Copy => pick!(&["Ctrl+Shift+C"], &["Cmd+C"]),
        Command::Paste => pick!(&["Ctrl+Shift+V"], &["Cmd+V"]),
        Command::Broadcast => pick!(&["Ctrl+Shift+I"], &["Cmd+Shift+I"]),
        Command::Settings => pick!(&["Ctrl+,"], &["Cmd+,", "Ctrl+,"]),
        Command::ShellPicker => &["Ctrl+Shift+S"],
        Command::SetupMenu => &["Ctrl+Shift+O"],
        Command::CheckUpdates => &["Ctrl+Shift+U"],
        Command::Help => &["F1", "Ctrl+Shift+H"],
    }
}

impl Keymap {
    /// The built-in shortcuts.
    pub fn defaults(mac: bool) -> Keymap {
        Keymap::new(mac, &BTreeMap::new()).0
    }

    /// The built-in shortcuts with `overrides` (the `[keys]` table) applied,
    /// and everything that could not be applied as written.
    pub fn new(mac: bool, overrides: &BTreeMap<String, KeyBinding>) -> (Keymap, Vec<Problem>) {
        let mut problems = Vec::new();
        let mut entries: Vec<Entry> = Command::ALL
            .iter()
            .map(|&command| Entry {
                command,
                chords: default_texts(command, mac)
                    .iter()
                    .map(|text| Chord::parse(text).expect("built-in chords parse"))
                    .collect(),
                custom: false,
            })
            .collect();

        for (name, binding) in overrides {
            let Some(command) = Command::from_name(name) else {
                problems.push(Problem::UnknownCommand(name.clone()));
                continue;
            };
            let texts = binding.texts();
            let mut chords: Vec<Chord> = Vec::new();
            for text in &texts {
                match Chord::parse(text) {
                    Ok(chord) if !chords.contains(&chord) => chords.push(chord),
                    Ok(_) => {}
                    Err(reason) => problems.push(Problem::BadChord {
                        command: command.name(),
                        text: (*text).to_string(),
                        reason,
                    }),
                }
            }
            if chords.is_empty() && !texts.is_empty() {
                problems.push(Problem::KeptDefaults {
                    command: command.name(),
                });
                continue;
            }
            if let Some(entry) = entries.iter_mut().find(|e| e.command == command) {
                entry.chords = chords;
                entry.custom = true;
            }
        }

        // A chord belongs to one command. Changed commands claim theirs first,
        // so a new binding takes the chord from a default; then list order.
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by_key(|&i| !entries[i].custom);
        let mut claimed: Vec<(Chord, Command)> = Vec::new();
        for i in order {
            let command = entries[i].command;
            let mut kept = Vec::new();
            for chord in std::mem::take(&mut entries[i].chords) {
                match claimed.iter().find(|(c, _)| *c == chord) {
                    Some((_, winner)) => problems.push(Problem::Taken {
                        chord: chord.display(mac),
                        winner: winner.name(),
                        loser: command.name(),
                    }),
                    None => {
                        claimed.push((chord, command));
                        kept.push(chord);
                    }
                }
            }
            entries[i].chords = kept;
        }
        (Keymap { mac, entries }, problems)
    }

    /// The command bound to this chord, if any.
    pub fn lookup(&self, chord: &Chord) -> Option<Command> {
        self.entries
            .iter()
            .find(|e| e.chords.contains(chord))
            .map(|e| e.command)
    }

    pub fn chords(&self, command: Command) -> &[Chord] {
        self.entries
            .iter()
            .find(|e| e.command == command)
            .map_or(&[], |e| e.chords.as_slice())
    }

    /// The chords of `command` for people, `Ctrl+Shift+T / Ctrl+PageDown`, or
    /// `unbound`.
    pub fn keys_text(&self, command: Command) -> String {
        let chords = self.chords(command);
        if chords.is_empty() {
            return "unbound".to_string();
        }
        chords
            .iter()
            .map(|c| c.display(self.mac))
            .collect::<Vec<_>>()
            .join(" / ")
    }

    /// Whether the chords are shown the way macOS names its keys.
    pub fn is_mac(&self) -> bool {
        self.mac
    }

    fn is_custom(&self, command: Command) -> bool {
        self.entries
            .iter()
            .any(|e| e.command == command && e.custom)
    }

    /// The text `myterm --shortcuts` prints: every command with its chords,
    /// then the problems found in `[keys]`.
    pub fn report(&self, problems: &[Problem]) -> String {
        let width = Command::ALL
            .iter()
            .map(|c| c.name().len())
            .max()
            .unwrap_or(0);
        let keys: Vec<String> = Command::ALL.iter().map(|&c| self.keys_text(c)).collect();
        let keys_width = keys.iter().map(String::len).max().unwrap_or(0);
        let mut out = String::new();
        for (command, keys) in Command::ALL.iter().zip(&keys) {
            let origin = if self.is_custom(*command) {
                "config"
            } else {
                "default"
            };
            out.push_str(&format!(
                "{:<width$}  {keys:<keys_width$}  {origin:<7}  {}\n",
                command.name(),
                command.describe(),
            ));
        }
        out.push_str("\nAlso fixed: Alt+1..9 (Cmd+1..9 on macOS) select a tab.\n");
        if problems.is_empty() {
            out.push_str("\nNo problems found.\n");
        } else {
            out.push_str("\nProblems:\n");
            for problem in problems {
                out.push_str(&format!("  {problem}\n"));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> Chord {
        Chord::parse(text).unwrap()
    }
    fn overrides(pairs: &[(&str, &str)]) -> BTreeMap<String, KeyBinding> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), KeyBinding::One(v.to_string())))
            .collect()
    }
    fn built(mac: bool, pairs: &[(&str, &str)]) -> (Keymap, Vec<Problem>) {
        Keymap::new(mac, &overrides(pairs))
    }

    #[test]
    fn parses_modifiers_in_any_order_and_case() {
        let c = chord("shift+CTRL+t");
        assert_eq!((c.ctrl, c.shift, c.alt, c.sup), (true, true, false, false));
        assert_eq!(c.key, Key::Char('t'));
        assert_eq!(chord("Cmd+Alt+Left").key, Key::Arrow(Left));
        assert_eq!(chord("F1").key, Key::F(1));
        assert_eq!(chord("Ctrl+,").key, Key::Char(','));
        let plus = chord("Ctrl++");
        assert_eq!(
            (plus.shift, plus.key),
            (true, Key::Char('=')),
            "`+` is Shift+="
        );
    }

    #[test]
    fn a_chord_must_not_swallow_plain_typing() {
        assert!(Chord::parse("T").is_err());
        assert!(Chord::parse("Shift+T").is_err());
        assert!(Chord::parse("F5").is_ok());
        assert!(Chord::parse("").is_err());
        assert!(Chord::parse("Ctrl+").is_err());
        assert!(Chord::parse("Hyper+T").is_err());
        assert!(Chord::parse("Ctrl+F13").is_err());
        assert!(Chord::parse("Ctrl+Banana").is_err());
    }

    #[test]
    fn display_round_trips() {
        for text in [
            "Ctrl+Shift+T",
            "Cmd+Alt+Left",
            "Ctrl+,",
            "F1",
            "Ctrl+PageDown",
        ] {
            let c = chord(text);
            assert_eq!(chord(&c.display(true)), c, "{text}");
            assert_eq!(chord(&c.display(false)), c, "{text}");
        }
        assert_eq!(
            chord("ctrl+shift+alt+up").display(false),
            "Ctrl+Shift+Alt+Up"
        );
    }

    #[test]
    fn a_shifted_symbol_is_the_same_chord_as_shift_and_the_key() {
        assert_eq!(chord("Cmd+Shift+]"), chord("Cmd+Shift+}"));
        let pressed = Chord::of_press(false, true, false, true, Key::Char('}'));
        assert_eq!(pressed, chord("Cmd+Shift+]"));
    }

    #[test]
    fn the_defaults_have_no_problems_and_no_shared_chord() {
        for mac in [false, true] {
            let (map, problems) = Keymap::new(mac, &BTreeMap::new());
            assert_eq!(problems, vec![], "mac={mac}");
            for command in Command::ALL {
                assert!(!map.chords(command).is_empty(), "{}", command.name());
            }
        }
    }

    #[test]
    fn default_bindings_keep_the_documented_chords() {
        let map = Keymap::defaults(false);
        assert_eq!(map.lookup(&chord("Ctrl+Shift+T")), Some(Command::NewTab));
        assert_eq!(map.lookup(&chord("Ctrl+Shift+I")), Some(Command::Broadcast));
        assert_eq!(map.lookup(&chord("Ctrl+Shift+O")), Some(Command::SetupMenu));
        assert_eq!(map.lookup(&chord("F1")), Some(Command::Help));
        assert_eq!(map.lookup(&chord("Ctrl+Tab")), Some(Command::NextTab));
        assert_eq!(
            map.lookup(&chord("Ctrl+Shift+Tab")),
            Some(Command::PreviousTab)
        );
        assert_eq!(
            map.lookup(&chord("Ctrl+C")),
            None,
            "plain Ctrl+C reaches the program"
        );
        let mac = Keymap::defaults(true);
        assert_eq!(mac.lookup(&chord("Cmd+T")), Some(Command::NewTab));
        assert_eq!(
            mac.lookup(&chord("Cmd+Shift+[")),
            Some(Command::PreviousTab)
        );
    }

    #[test]
    fn config_replaces_the_chords_of_a_command() {
        let (map, problems) = built(false, &[("new-tab", "Ctrl+Alt+N")]);
        assert_eq!(problems, vec![]);
        assert_eq!(map.lookup(&chord("Ctrl+Alt+N")), Some(Command::NewTab));
        assert_eq!(map.lookup(&chord("Ctrl+Shift+T")), None);
        assert!(map.is_custom(Command::NewTab));
        // Other commands are untouched.
        assert_eq!(map.lookup(&chord("Ctrl+Shift+W")), Some(Command::ClosePane));
    }

    #[test]
    fn a_list_binds_several_chords_and_none_unbinds() {
        let mut keys = BTreeMap::new();
        keys.insert(
            "paste".to_string(),
            KeyBinding::Many(vec![
                "Ctrl+Shift+V".into(),
                "Shift+Insert".into(),
                "Alt+V".into(),
            ]),
        );
        keys.insert("broadcast".to_string(), KeyBinding::One("none".into()));
        keys.insert("copy".to_string(), KeyBinding::Many(vec![]));
        let (map, problems) = Keymap::new(false, &keys);
        // Shift+Insert is not a chord this version knows; the rest apply.
        assert_eq!(problems.len(), 1);
        assert_eq!(map.lookup(&chord("Alt+V")), Some(Command::Paste));
        assert_eq!(map.lookup(&chord("Ctrl+Shift+V")), Some(Command::Paste));
        assert_eq!(map.keys_text(Command::Broadcast), "unbound");
        assert_eq!(map.lookup(&chord("Ctrl+Shift+C")), None);
    }

    #[test]
    fn a_bad_entry_is_reported_and_the_command_keeps_its_default() {
        let (map, problems) = built(
            false,
            &[
                ("new-tab", "Hyper+T"),
                ("no-such", "Ctrl+X"),
                ("close-pane", "W"),
            ],
        );
        assert_eq!(map.lookup(&chord("Ctrl+Shift+T")), Some(Command::NewTab));
        assert_eq!(map.lookup(&chord("Ctrl+Shift+W")), Some(Command::ClosePane));
        assert!(problems.contains(&Problem::UnknownCommand("no-such".into())));
        assert!(problems.contains(&Problem::KeptDefaults { command: "new-tab" }));
        assert!(problems.contains(&Problem::KeptDefaults {
            command: "close-pane"
        }));
        assert_eq!(
            problems
                .iter()
                .filter(|p| matches!(p, Problem::BadChord { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn a_changed_command_takes_a_chord_from_a_default_and_it_is_reported() {
        let (map, problems) = built(false, &[("copy", "Ctrl+Shift+T")]);
        assert_eq!(map.lookup(&chord("Ctrl+Shift+T")), Some(Command::Copy));
        assert_eq!(
            map.chords(Command::NewTab),
            &[],
            "new-tab lost its only chord"
        );
        assert_eq!(
            problems,
            vec![Problem::Taken {
                chord: "Ctrl+Shift+T".into(),
                winner: "copy",
                loser: "new-tab",
            }]
        );
    }

    #[test]
    fn two_changed_commands_on_one_chord_leave_it_to_the_first_in_list_order() {
        let (map, problems) = built(false, &[("paste", "Ctrl+Alt+X"), ("copy", "Ctrl+Alt+X")]);
        assert_eq!(map.lookup(&chord("Ctrl+Alt+X")), Some(Command::Copy));
        assert_eq!(problems.len(), 1);
    }

    #[test]
    fn the_report_lists_every_command_and_the_problems() {
        let (map, problems) = built(false, &[("new-tab", "Ctrl+Alt+N"), ("zzz", "Ctrl+Z")]);
        let report = map.report(&problems);
        for command in Command::ALL {
            assert!(report.contains(command.name()), "{}", command.name());
        }
        assert!(report.contains("Ctrl+Alt+N"));
        assert!(report.contains("config"));
        assert!(report.contains("`zzz` is not a command"));
        assert!(Keymap::defaults(false)
            .report(&[])
            .contains("No problems found."));
    }

    #[test]
    fn names_are_unique_and_round_trip() {
        for command in Command::ALL {
            assert_eq!(Command::from_name(command.name()), Some(command));
        }
        let mut names: Vec<_> = Command::ALL.iter().map(|c| c.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Command::ALL.len());
    }
}
