//! Command-line arguments.
//!
//! Parsing is pure so it can be tested without a window. The application
//! decides what to do with the result.
//!
//! Supported: `-e <command> [args...]` (everything after it is the command),
//! `--` (same, for callers that prefer it), `--working-directory <dir>`,
//! `--app-id <id>`, `--title <text>`, `--shortcuts`,
//! `--help` and `--version`. Anything else is an error, so a launcher that
//! passes a flag myTerm does not understand finds out instead of being ignored.

use std::path::PathBuf;

/// What was asked for on the command line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cli {
    /// Program and arguments to run in the first tab instead of the shell.
    pub command: Option<Vec<String>>,
    /// Directory the first tab starts in.
    pub working_directory: Option<PathBuf>,
    /// Wayland `app_id` / X11 class of the terminal window, for window rules.
    pub app_id: Option<String>,
    /// Title of the terminal window, in place of the configured one.
    pub title: Option<String>,
    /// Print the usage and exit.
    pub help: bool,
    /// Print the version and exit.
    pub version: bool,
    /// Print every keyboard shortcut and the problems in `[keys]`, then exit.
    pub shortcuts: bool,
}

/// A command line myTerm cannot act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    UnknownOption(String),
    MissingValue(&'static str),
    MissingCommand(&'static str),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownOption(arg) => write!(f, "unknown option `{arg}`"),
            Self::MissingValue(option) => write!(f, "`{option}` needs a value"),
            Self::MissingCommand(option) => write!(f, "`{option}` needs a command to run"),
        }
    }
}

impl std::error::Error for CliError {}

/// The usage text printed by `--help`.
pub const USAGE: &str = "\
Usage: myterm [OPTIONS] [-e COMMAND [ARGS...]]

Options:
  -e COMMAND [ARGS...]        Run COMMAND in the first tab instead of the shell.
                              Everything after -e belongs to the command.
  --                          Same as -e, for callers that use it as a separator.
  --working-directory DIR     Start the first tab in DIR.
  --app-id ID                 Set the window's Wayland app_id / X11 class.
  --title TITLE               Set the window title.
  --shortcuts                 Print every keyboard shortcut and any problem with
                              [keys] in config.toml, then exit (status 1 on problems).
  -h, --help                  Print this help and exit.
  -V, --version               Print the version and exit.
";

/// Parse the arguments after the program name.
pub fn parse<I, S>(args: I) -> Result<Cli, CliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut cli = Cli::default();
    let mut args = args.into_iter().map(Into::into);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => cli.help = true,
            "-V" | "--version" => cli.version = true,
            "--shortcuts" => cli.shortcuts = true,
            "-e" | "--" => {
                let name = if arg == "-e" { "-e" } else { "--" };
                let command: Vec<String> = args.by_ref().collect();
                if command.is_empty() {
                    return Err(CliError::MissingCommand(name));
                }
                cli.command = Some(command);
            }
            _ => {
                // `--option value` or `--option=value`.
                let (name, joined) = match arg.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_string())),
                    None => (arg.as_str(), None),
                };
                let option = match name {
                    "--working-directory" => "--working-directory",
                    "--app-id" => "--app-id",
                    "--title" => "--title",
                    _ => return Err(CliError::UnknownOption(arg)),
                };
                let value = joined
                    .or_else(|| args.next())
                    .filter(|v| !v.is_empty())
                    .ok_or(CliError::MissingValue(option))?;
                match option {
                    "--app-id" => cli.app_id = Some(value),
                    "--title" => cli.title = Some(value),
                    _ => cli.working_directory = Some(PathBuf::from(value)),
                }
            }
        }
    }
    Ok(cli)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Cli, CliError> {
        parse(args.iter().copied())
    }

    #[test]
    fn no_arguments_means_a_plain_start() {
        assert_eq!(parsed(&[]).unwrap(), Cli::default());
    }

    #[test]
    fn shortcuts_is_a_flag_and_stays_inside_a_dash_e_command() {
        assert!(parsed(&["--shortcuts"]).unwrap().shortcuts);
        let cli = parsed(&["-e", "ls", "--shortcuts"]).unwrap();
        assert!(!cli.shortcuts);
        assert_eq!(cli.command.unwrap(), ["ls", "--shortcuts"]);
    }

    #[test]
    fn dash_e_takes_the_rest_as_the_command() {
        let cli = parsed(&["-e", "btop", "-u", "500"]).unwrap();
        assert_eq!(
            cli.command,
            Some(vec!["btop".into(), "-u".into(), "500".into()])
        );
    }

    #[test]
    fn options_after_dash_e_belong_to_the_command() {
        let cli = parsed(&["-e", "ls", "--help", "-V"]).unwrap();
        assert_eq!(cli.command.unwrap(), ["ls", "--help", "-V"]);
        assert!(!cli.help && !cli.version);
    }

    #[test]
    fn double_dash_works_like_dash_e() {
        let cli = parsed(&["--", "vim", "notes.txt"]).unwrap();
        assert_eq!(cli.command.unwrap(), ["vim", "notes.txt"]);
    }

    #[test]
    fn dash_e_without_a_command_is_an_error() {
        assert_eq!(parsed(&["-e"]), Err(CliError::MissingCommand("-e")));
        assert_eq!(parsed(&["--"]), Err(CliError::MissingCommand("--")));
    }

    #[test]
    fn working_directory_takes_a_separate_or_joined_value() {
        let a = parsed(&["--working-directory", "/tmp"]).unwrap();
        let b = parsed(&["--working-directory=/tmp"]).unwrap();
        assert_eq!(a.working_directory, Some(PathBuf::from("/tmp")));
        assert_eq!(a, b);
    }

    #[test]
    fn working_directory_without_a_value_is_an_error() {
        let missing = Err(CliError::MissingValue("--working-directory"));
        assert_eq!(parsed(&["--working-directory"]), missing);
        assert_eq!(parsed(&["--working-directory="]), missing);
    }

    #[test]
    fn working_directory_combines_with_a_command() {
        let cli = parsed(&["--working-directory", "/srv", "-e", "htop"]).unwrap();
        assert_eq!(cli.working_directory, Some(PathBuf::from("/srv")));
        assert_eq!(cli.command.unwrap(), ["htop"]);
    }

    #[test]
    fn app_id_and_title_take_a_separate_or_joined_value() {
        let a = parsed(&["--app-id", "org.test.tui", "--title", "a = b"]).unwrap();
        let b = parsed(&["--app-id=org.test.tui", "--title=a = b"]).unwrap();
        assert_eq!(a.app_id.as_deref(), Some("org.test.tui"));
        assert_eq!(a.title.as_deref(), Some("a = b"));
        assert_eq!(a, b);
    }

    #[test]
    fn app_id_and_title_without_a_value_are_errors() {
        for option in ["--app-id", "--title"] {
            let missing = Err(CliError::MissingValue(option));
            assert_eq!(parsed(&[option]), missing);
            assert_eq!(parsed(&[&format!("{option}=")]), missing);
        }
    }

    #[test]
    fn help_and_version_are_recognised_in_both_spellings() {
        assert!(parsed(&["-h"]).unwrap().help);
        assert!(parsed(&["--help"]).unwrap().help);
        assert!(parsed(&["-V"]).unwrap().version);
        assert!(parsed(&["--version"]).unwrap().version);
    }

    #[test]
    fn an_unknown_option_is_an_error_not_ignored() {
        assert_eq!(
            parsed(&["--nope"]),
            Err(CliError::UnknownOption("--nope".into()))
        );
        assert_eq!(
            parsed(&["stray"]),
            Err(CliError::UnknownOption("stray".into()))
        );
    }
}
