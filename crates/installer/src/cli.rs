//! Command-line flags and the text (non-interactive) flow.

use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::path::PathBuf;

use crate::payload::PayloadError;
use crate::plan::{self, Env, Os, Outcome, Payload};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Install,
    Uninstall,
    Help,
    Version,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub action: Action,
    /// Skip the confirmation question.
    pub yes: bool,
    /// Show what would happen without touching the disk.
    pub dry_run: bool,
    pub prefix: Option<PathBuf>,
    /// Wait until standard input is closed before touching anything. myTerm
    /// holds the other end of that pipe while it runs, so this is how an update
    /// waits for the application to exit.
    pub after_exit: bool,
    /// Start myTerm again when done.
    pub launch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError(pub String);

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CliError {}

pub const HELP: &str = "\
myTerm installer

Installs myTerm, with its icon and launcher entry, for the current user.
The myTerm binary is carried inside this installer; nothing is downloaded.

USAGE:
    myterm-installer [OPTIONS]

OPTIONS:
    -y, --yes          Do not ask for confirmation
        --dry-run      Show what would happen without changing anything
        --uninstall    Remove what the installer put on this machine
        --prefix <DIR> Install somewhere else (Linux: replaces ~/.local;
                       macOS: the folder that holds myTerm.app;
                       Windows: the folder that holds the myTerm directory)
    -h, --help         Show this help
    -V, --version      Show the installer version

Used by myTerm when it updates itself:
        --after-exit   Wait until standard input is closed before installing
                       (myTerm keeps it open until it has exited)
        --launch       Start myTerm again when done

An existing file with different contents is never overwritten silently: it is
kept next to the new one as <name>.myterm-backup. On macOS the backups go to
a myTerm-backups folder next to myTerm.app, and the app is signed ad-hoc.
";

pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Options, CliError> {
    let mut options = Options {
        action: Action::Install,
        yes: false,
        dry_run: false,
        prefix: None,
        after_exit: false,
        launch: false,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-y" | "--yes" => options.yes = true,
            "--dry-run" => options.dry_run = true,
            "--uninstall" => options.action = Action::Uninstall,
            "--after-exit" => options.after_exit = true,
            "--launch" => options.launch = true,
            "-h" | "--help" => options.action = Action::Help,
            "-V" | "--version" => options.action = Action::Version,
            "--prefix" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError("--prefix needs a directory".into()))?;
                options.prefix = Some(PathBuf::from(value));
            }
            other if other.starts_with("--prefix=") => {
                options.prefix = Some(PathBuf::from(&other["--prefix=".len()..]));
            }
            other if other.starts_with('-') => {
                return Err(CliError(format!("unknown option `{other}`. Try --help.")));
            }
            other => {
                return Err(CliError(format!(
                    "unexpected argument `{other}`. Try --help."
                )));
            }
        }
    }
    Ok(options)
}

/// Build the install location from the process environment, through `get`.
pub fn detect_env(
    os: Os,
    prefix: Option<PathBuf>,
    get: impl Fn(&str) -> Option<OsString>,
) -> Result<Env, CliError> {
    let var = |name: &str| get(name).filter(|value| !value.is_empty());
    let home_var = if os == Os::Windows {
        "USERPROFILE"
    } else {
        "HOME"
    };
    let home = var(home_var).map(PathBuf::from).ok_or_else(|| {
        CliError(format!(
            "{home_var} is not set; cannot find your home directory"
        ))
    })?;
    let local_app_data = if os == Os::Windows {
        var("LOCALAPPDATA").map(PathBuf::from)
    } else {
        None
    };
    let app_data = if os == Os::Windows {
        var("APPDATA").map(PathBuf::from)
    } else {
        None
    };
    Ok(Env {
        os,
        home,
        local_app_data,
        app_data,
        prefix,
    })
}

fn os_label(os: Os) -> &'static str {
    match os {
        Os::Linux => "Linux",
        Os::MacOs => "macOS",
        Os::Windows => "Windows",
    }
}

fn confirm(question: &str, input: &mut impl BufRead, out: &mut impl Write) -> bool {
    let _ = write!(out, "{question} [y/N] ");
    let _ = out.flush();
    let mut line = String::new();
    // End of input counts as "no": never proceed without an explicit answer.
    if input.read_line(&mut line).unwrap_or(0) == 0 {
        let _ = writeln!(out);
        return false;
    }
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// Run the text flow. Returns the process exit code.
pub fn run(
    options: &Options,
    env: &Env,
    payload: Result<Payload, PayloadError>,
    input: &mut impl BufRead,
    out: &mut impl Write,
    err: &mut impl Write,
) -> i32 {
    match options.action {
        Action::Help => {
            let _ = write!(out, "{HELP}");
            0
        }
        Action::Version => {
            let _ = writeln!(out, "myterm-installer {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Action::Install => match payload {
            Ok(payload) => install(options, env, &payload, input, out, err),
            Err(error) => {
                let _ = writeln!(err, "error: {error}");
                1
            }
        },
        Action::Uninstall => uninstall(options, env, input, out, err),
    }
}

fn install(
    options: &Options,
    env: &Env,
    payload: &Payload,
    input: &mut impl BufRead,
    out: &mut impl Write,
    err: &mut impl Write,
) -> i32 {
    let plan = plan::plan_install(env, payload);
    let _ = writeln!(out, "myTerm {} for {}", payload.version, os_label(env.os));
    let _ = writeln!(out, "\nFiles to install:");
    for path in plan.paths() {
        let _ = writeln!(out, "  {}", path.display());
    }

    if options.dry_run {
        return match plan::apply(&plan, true) {
            Ok(outcomes) => {
                let _ = writeln!(out);
                for outcome in &outcomes {
                    let _ = writeln!(out, "  would {}", describe(outcome, true));
                }
                let _ = writeln!(out, "\nDry run: nothing was written.");
                0
            }
            Err(error) => fail(err, &error),
        };
    }

    if !options.yes && !confirm("\nProceed?", input, out) {
        let _ = writeln!(out, "Cancelled. Nothing was changed.");
        return 0;
    }

    match plan::apply(&plan, false) {
        Ok(outcomes) => {
            let _ = writeln!(out);
            for outcome in &outcomes {
                let _ = writeln!(out, "  {}", describe(outcome, false));
            }
            let _ = writeln!(out, "\nmyTerm {} installed.", payload.version);
            0
        }
        Err(error) => fail(err, &error),
    }
}

fn uninstall(
    options: &Options,
    env: &Env,
    input: &mut impl BufRead,
    out: &mut impl Write,
    err: &mut impl Write,
) -> i32 {
    let plan = plan::plan_uninstall(env);
    let present = plan::present_paths(&plan);
    if present.is_empty() {
        let _ = writeln!(out, "Nothing to remove: myTerm is not installed here.");
        return 0;
    }

    let _ = writeln!(out, "Files to remove:");
    for path in &present {
        let _ = writeln!(out, "  {}", path.display());
    }
    if options.dry_run {
        let _ = writeln!(out, "\nDry run: nothing was removed.");
        return 0;
    }
    if !options.yes && !confirm("\nRemove these files?", input, out) {
        let _ = writeln!(out, "Cancelled. Nothing was changed.");
        return 0;
    }
    match plan::remove(&plan, false) {
        Ok(outcomes) => {
            let removed = outcomes
                .iter()
                .filter(|o| matches!(o, Outcome::Removed(_)))
                .count();
            let _ = writeln!(
                out,
                "\nmyTerm removed ({removed} files). Backups named *.myterm-backup are left in place."
            );
            0
        }
        Err(error) => fail(err, &error),
    }
}

fn fail(err: &mut impl Write, error: &std::io::Error) -> i32 {
    let _ = writeln!(err, "error: {error}");
    1
}

pub(crate) fn describe(outcome: &Outcome, future: bool) -> String {
    match outcome {
        Outcome::Created(path) => format!(
            "{} {}",
            if future { "create" } else { "created " },
            path.display()
        ),
        Outcome::Replaced { path, backup } => format!(
            "{} {} (backup: {})",
            if future { "replace" } else { "replaced" },
            path.display(),
            backup.display()
        ),
        Outcome::Unchanged(path) => format!(
            "{} {}",
            if future { "keep" } else { "unchanged" },
            path.display()
        ),
        Outcome::Refreshed(path) => format!(
            "{} {}",
            if future { "refresh" } else { "refreshed" },
            path.display()
        ),
        Outcome::Removed(path) => format!("remove {}", path.display()),
        Outcome::Missing(path) => format!("skip {}", path.display()),
        Outcome::Moved { from, to } => {
            format!("move {} to {}", from.display(), to.display())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::PNG_SIZES_FOR_TESTS;
    use std::io::Cursor;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_update_flags_are_off_by_default_and_each_turns_on_alone() {
        let o = parse(args(&["--yes"])).unwrap();
        assert!(!o.after_exit && !o.launch);
        let o = parse(args(&["--after-exit"])).unwrap();
        assert!(o.after_exit && !o.launch);
        let o = parse(args(&["--launch"])).unwrap();
        assert!(!o.after_exit && o.launch);
        let o = parse(args(&[
            "--yes",
            "--prefix",
            "/p",
            "--after-exit",
            "--launch",
        ]))
        .unwrap();
        assert!(o.yes && o.after_exit && o.launch);
        assert_eq!(o.prefix, Some(PathBuf::from("/p")));
        assert_eq!(o.action, Action::Install);
    }

    #[test]
    fn the_update_flags_do_not_change_what_the_older_flags_mean() {
        let o = parse(args(&["--uninstall", "--yes"])).unwrap();
        assert_eq!(
            (o.action, o.yes, o.after_exit, o.launch),
            (Action::Uninstall, true, false, false)
        );
        assert!(
            parse(args(&["--after-exit=1"])).is_err(),
            "it takes no value"
        );
        assert!(parse(args(&["--launch", "extra"])).is_err());
    }

    #[test]
    fn no_arguments_means_an_interactive_install() {
        let o = parse(args(&[])).unwrap();
        assert_eq!(
            o,
            Options {
                action: Action::Install,
                yes: false,
                dry_run: false,
                prefix: None,
                after_exit: false,
                launch: false,
            }
        );
    }

    #[test]
    fn every_flag_is_understood() {
        let o = parse(args(&["--yes", "--dry-run", "--prefix", "/opt/x"])).unwrap();
        assert!(o.yes && o.dry_run);
        assert_eq!(o.prefix, Some(PathBuf::from("/opt/x")));
        assert!(parse(args(&["-y"])).unwrap().yes);
        assert_eq!(
            parse(args(&["--prefix=/a/b"])).unwrap().prefix,
            Some(PathBuf::from("/a/b"))
        );
        assert_eq!(
            parse(args(&["--uninstall"])).unwrap().action,
            Action::Uninstall
        );
        assert_eq!(parse(args(&["--help"])).unwrap().action, Action::Help);
        assert_eq!(parse(args(&["-h"])).unwrap().action, Action::Help);
        assert_eq!(parse(args(&["--version"])).unwrap().action, Action::Version);
        assert_eq!(parse(args(&["-V"])).unwrap().action, Action::Version);
    }

    #[test]
    fn unknown_flags_and_missing_values_are_errors() {
        let e = parse(args(&["--frobnicate"])).unwrap_err();
        assert!(e.0.contains("--frobnicate"), "{e}");
        let e = parse(args(&["--prefix"])).unwrap_err();
        assert!(e.0.contains("--prefix"), "{e}");
        assert!(
            parse(args(&["install"])).is_err(),
            "positional arguments are not accepted"
        );
    }

    #[test]
    fn help_documents_every_flag() {
        for flag in [
            "--yes",
            "--dry-run",
            "--uninstall",
            "--prefix",
            "--help",
            "--version",
        ] {
            assert!(HELP.contains(flag), "help is missing {flag}");
        }
    }

    fn getter(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn env_uses_home_on_unix_and_userprofile_on_windows() {
        let e = detect_env(Os::Linux, None, getter(&[("HOME", "/home/u")])).unwrap();
        assert_eq!(e.home, PathBuf::from("/home/u"));
        let e = detect_env(
            Os::Windows,
            None,
            getter(&[
                ("USERPROFILE", "C:\\Users\\u"),
                ("LOCALAPPDATA", "C:\\Users\\u\\AppData\\Local"),
            ]),
        )
        .unwrap();
        assert_eq!(e.home, PathBuf::from("C:\\Users\\u"));
        assert_eq!(
            e.local_app_data,
            Some(PathBuf::from("C:\\Users\\u\\AppData\\Local"))
        );
    }

    #[test]
    fn env_without_a_home_is_an_error_that_names_the_variable() {
        let e = detect_env(Os::Linux, None, getter(&[])).unwrap_err();
        assert!(e.0.contains("HOME"), "{e}");
        let e = detect_env(Os::Windows, None, getter(&[])).unwrap_err();
        assert!(e.0.contains("USERPROFILE"), "{e}");
    }

    // ---- the text flow ----

    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);

    fn home() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "myterm-installer-cli-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn env_in(home: &std::path::Path) -> Env {
        Env {
            os: Os::Linux,
            home: home.to_path_buf(),
            local_app_data: None,
            app_data: None,
            prefix: None,
        }
    }

    fn payload() -> Payload {
        Payload {
            version: "1.2.3".into(),
            binary: b"BIN".to_vec(),
            desktop: "[Desktop Entry]\n".into(),
            svg: b"<svg/>".to_vec(),
            png: PNG_SIZES_FOR_TESTS
                .iter()
                .map(|s| (*s, vec![1, 2, 3]))
                .collect(),
            icns: vec![1],
            ico: vec![1],
        }
    }

    struct Ran {
        code: i32,
        out: String,
        err: String,
    }

    fn go(
        options: Options,
        home: &std::path::Path,
        payload: Result<Payload, PayloadError>,
        stdin: &str,
    ) -> Ran {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(
            &options,
            &env_in(home),
            payload,
            &mut Cursor::new(stdin.as_bytes().to_vec()),
            &mut out,
            &mut err,
        );
        Ran {
            code,
            out: String::from_utf8(out).unwrap(),
            err: String::from_utf8(err).unwrap(),
        }
    }

    fn opts(action: Action, yes: bool, dry_run: bool) -> Options {
        Options {
            action,
            yes,
            dry_run,
            prefix: None,
            after_exit: false,
            launch: false,
        }
    }

    #[test]
    fn yes_installs_without_asking_and_reports_each_file() {
        let h = home();
        let r = go(opts(Action::Install, true, false), &h, Ok(payload()), "");
        assert_eq!(r.code, 0, "{}", r.err);
        assert_eq!(std::fs::read(h.join(".local/bin/myterm")).unwrap(), b"BIN");
        assert!(
            r.out.replace('\\', "/").contains(".local/bin/myterm"),
            "{}",
            r.out
        );
        assert!(r.out.contains("installed"), "{}", r.out);
        assert!(
            !r.out.contains("Proceed"),
            "must not ask with --yes: {}",
            r.out
        );
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn dry_run_lists_the_plan_and_writes_nothing() {
        let h = home();
        let r = go(opts(Action::Install, true, true), &h, Ok(payload()), "");
        assert_eq!(r.code, 0);
        assert!(r.out.replace('\\', "/").contains(".local/bin/myterm"));
        assert!(r.out.to_lowercase().contains("dry run"), "{}", r.out);
        assert!(!h.join(".local").exists());
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn without_yes_it_asks_and_only_y_proceeds() {
        let h = home();
        let r = go(
            opts(Action::Install, false, false),
            &h,
            Ok(payload()),
            "n\n",
        );
        assert_eq!(r.code, 0);
        assert!(r.out.contains("Proceed"), "{}", r.out);
        assert!(r.out.to_lowercase().contains("cancel"), "{}", r.out);
        assert!(!h.join(".local").exists());

        for answer in ["", "\n", "maybe\n"] {
            let r = go(
                opts(Action::Install, false, false),
                &h,
                Ok(payload()),
                answer,
            );
            assert!(
                r.out.to_lowercase().contains("cancel"),
                "{answer:?}: {}",
                r.out
            );
            assert!(!h.join(".local").exists(), "{answer:?} must not install");
        }

        let r = go(
            opts(Action::Install, false, false),
            &h,
            Ok(payload()),
            "y\n",
        );
        assert_eq!(r.code, 0);
        assert!(h.join(".local/bin/myterm").exists());
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn a_missing_binary_fails_with_the_fix_and_writes_nothing() {
        let h = home();
        let r = go(
            opts(Action::Install, true, false),
            &h,
            Err(PayloadError::MissingBinary),
            "",
        );
        assert_eq!(r.code, 1);
        assert!(
            r.err.contains("cargo build --release -p myterm"),
            "{}",
            r.err
        );
        assert!(!h.join(".local").exists());
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn replacing_a_file_reports_the_backup() {
        let h = home();
        let bin = h.join(".local/bin/myterm");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, b"OLD").unwrap();
        let r = go(opts(Action::Install, true, false), &h, Ok(payload()), "");
        assert!(r.out.contains("backup"), "{}", r.out);
        assert!(r.out.contains("myterm.myterm-backup"), "{}", r.out);
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn uninstall_works_without_a_payload_and_lists_only_existing_files() {
        let h = home();
        go(opts(Action::Install, true, false), &h, Ok(payload()), "");
        let r = go(
            opts(Action::Uninstall, false, false),
            &h,
            Err(PayloadError::MissingBinary),
            "n\n",
        );
        assert!(
            r.out.replace('\\', "/").contains(".local/bin/myterm"),
            "{}",
            r.out
        );
        assert!(
            !r.out.contains("16x16/apps/myterm.png.myterm"),
            "no phantom entries"
        );
        assert!(h.join(".local/bin/myterm").exists(), "declined");

        let r = go(
            opts(Action::Uninstall, true, false),
            &h,
            Err(PayloadError::MissingBinary),
            "",
        );
        assert_eq!(r.code, 0, "{}", r.err);
        assert!(!h.join(".local/bin/myterm").exists());
        assert!(r.out.contains("removed"), "{}", r.out);
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn uninstall_with_nothing_installed_says_so() {
        let h = home();
        let r = go(
            opts(Action::Uninstall, true, false),
            &h,
            Err(PayloadError::MissingBinary),
            "",
        );
        assert_eq!(r.code, 0);
        assert!(r.out.contains("Nothing to remove"), "{}", r.out);
        std::fs::remove_dir_all(&h).unwrap();
    }
}
