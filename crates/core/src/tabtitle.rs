//! What a tab says: the program running in it, or the folder it is in.
//!
//! Pure helpers so the wording, the shortening and the scrolling can be
//! tested without a window or a process.

/// Interpreters whose first argument is the program the user really ran, as in
/// `node /usr/lib/claude/cli.js`.
const INTERPRETERS: &[&str] = &[
    "node", "nodejs", "bun", "deno", "python", "python3", "ruby", "perl", "java", "sh", "bash",
    "zsh", "fish",
];

fn file_name(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.strip_suffix(".exe").unwrap_or(name)
}

/// The program a process is running, from its command line (arguments split
/// by NUL, as in `/proc/<pid>/cmdline`).
///
/// This is the name of the executable, or of the script it runs when the
/// executable is an interpreter such as `node`. A leading `-` (a login shell)
/// is dropped.
pub fn program_name(cmdline: &[u8]) -> Option<String> {
    let mut args = cmdline
        .split(|b| *b == 0)
        .filter(|arg| !arg.is_empty())
        .map(|arg| String::from_utf8_lossy(arg).into_owned());
    let first = args.next()?;
    let name = file_name(&first).trim_start_matches('-').to_string();
    if INTERPRETERS.contains(&name.as_str()) {
        let script = args.find(|arg| !arg.starts_with('-'));
        if let Some(script) = script {
            let script = file_name(&script);
            if !script.is_empty() {
                return Some(script.to_string());
            }
        }
    }
    Some(name).filter(|name| !name.is_empty())
}

/// `path` with the home folder written as `~`.
pub fn display_path(path: &str, home: Option<&str>) -> String {
    if let Some(home) = home.filter(|h| !h.is_empty() && *h != "/") {
        if path == home {
            return "~".to_string();
        }
        if let Some(rest) = path.strip_prefix(home).filter(|r| r.starts_with('/')) {
            return format!("~{rest}");
        }
    }
    path.to_string()
}

/// `text` cut to `max` characters, ending in an ellipsis when it was longer.
pub fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{kept}\u{2026}")
}

/// A path that fits in `max` characters: the path itself when it fits, else
/// `.../` and the last folder (cut if that is still too long).
pub fn short_path(path: &str, max: usize) -> String {
    if path.chars().count() <= max {
        return path.to_string();
    }
    let last = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path);
    if last.is_empty() {
        return clip(path, max);
    }
    clip(&format!(".../{last}"), max)
}

/// A window of `width` characters over `text` that moves one character per
/// `tick`, wrapping around with a gap, like a marquee. Text that already fits
/// is returned as it is.
pub fn marquee(text: &str, width: usize, tick: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if width == 0 || chars.len() <= width {
        return text.to_string();
    }
    let mut ring = chars;
    ring.extend("   \u{00b7}   ".chars());
    let start = tick % ring.len();
    (0..width).map(|i| ring[(start + i) % ring.len()]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(args: &[&str]) -> Vec<u8> {
        args.join("\0").into_bytes()
    }

    #[test]
    fn a_program_is_its_executable_name() {
        assert_eq!(
            program_name(&cmd(&["/usr/bin/opencode"])),
            Some("opencode".into())
        );
        assert_eq!(
            program_name(&cmd(&["claude", "--resume"])),
            Some("claude".into())
        );
        assert_eq!(program_name(&cmd(&["-zsh"])), Some("zsh".into()));
        assert_eq!(
            program_name(&cmd(&["C:\\bin\\tool.exe"])),
            Some("tool".into())
        );
    }

    #[test]
    fn an_interpreter_gives_way_to_the_script_it_runs() {
        assert_eq!(
            program_name(&cmd(&["node", "/usr/lib/node_modules/claude/cli.js", "x"])),
            Some("cli.js".into())
        );
        assert_eq!(
            program_name(&cmd(&["python3", "-u", "/opt/app/run.py"])),
            Some("run.py".into())
        );
        assert_eq!(
            program_name(&cmd(&["node"])),
            Some("node".into()),
            "a bare REPL"
        );
        assert_eq!(program_name(&cmd(&["node", "-e"])), Some("node".into()));
    }

    #[test]
    fn an_empty_command_line_has_no_program() {
        assert_eq!(program_name(b""), None);
        assert_eq!(program_name(b"\0\0"), None);
    }

    #[test]
    fn home_is_written_as_a_tilde() {
        let home = Some("/home/u");
        assert_eq!(display_path("/home/u", home), "~");
        assert_eq!(display_path("/home/u/src/x", home), "~/src/x");
        assert_eq!(display_path("/home/user2", home), "/home/user2");
        assert_eq!(display_path("/srv", None), "/srv");
        assert_eq!(display_path("/x", Some("/")), "/x");
    }

    #[test]
    fn a_short_path_stays_and_a_long_one_keeps_its_last_folder() {
        assert_eq!(short_path("~/src", 18), "~/src");
        assert_eq!(short_path("/home/user/projects/myTerm", 18), ".../myTerm");
        assert_eq!(short_path("/home/user/a/", 8), ".../a");
        assert_eq!(short_path("/", 4), "/");
        let long = short_path("/x/a-folder-with-a-very-long-name", 12);
        assert_eq!(long.chars().count(), 12);
        assert!(long.ends_with('\u{2026}'), "{long}");
    }

    #[test]
    fn the_marquee_moves_one_character_per_tick_and_wraps() {
        let text = "abcdefghij";
        assert_eq!(marquee(text, 4, 0), "abcd");
        assert_eq!(marquee(text, 4, 1), "bcde");
        assert_eq!(marquee(text, 4, 8), "ij  ");
        let ring = 10 + "   \u{00b7}   ".chars().count();
        assert_eq!(marquee(text, 4, ring), "abcd", "it comes back to the start");
    }

    #[test]
    fn text_that_fits_does_not_scroll() {
        assert_eq!(marquee("abc", 4, 7), "abc");
        assert_eq!(marquee("abcd", 4, 7), "abcd");
        assert_eq!(marquee("abc", 0, 1), "abc");
    }

    #[test]
    fn a_window_always_has_the_same_width() {
        for tick in 0..40 {
            assert_eq!(
                marquee("/home/user/projects/myTerm/crates", 12, tick)
                    .chars()
                    .count(),
                12
            );
        }
    }
}
