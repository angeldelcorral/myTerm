use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use myterm_installer::cli::{self, Action};
use myterm_installer::launch;
use myterm_installer::payload;
use myterm_installer::plan::{Env, Os};
use myterm_installer::tui;

fn main() -> ExitCode {
    let options = match cli::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(2);
        }
    };

    let os = Os::current();
    let env = match cli::detect_env(os, options.prefix.clone(), |name| std::env::var_os(name)) {
        Ok(env) => env,
        // `--help` and `--version` do not touch the disk, so they work without a home.
        Err(_) if matches!(options.action, Action::Help | Action::Version) => Env {
            os,
            home: PathBuf::new(),
            local_app_data: None,
            app_data: None,
            prefix: None,
        },
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(1);
        }
    };

    // An update waits for myTerm to exit before it replaces any file. myTerm
    // keeps our standard input open while it runs, so the end of input means
    // it is gone.
    if options.after_exit && options.action == Action::Install {
        if !launch::wait_until_closed(io::stdin(), Duration::from_secs(120)) {
            eprintln!("error: myTerm did not close in time; nothing was changed.");
            return ExitCode::from(1);
        }
        // Give the system a moment to release the executable (Windows keeps
        // it locked for a short while after the process ends).
        std::thread::sleep(Duration::from_millis(500));
    }

    // A person at a terminal gets the interactive screens; scripts, `--yes`
    // and `--dry-run` keep the plain text flow.
    let interactive = options.action == Action::Install
        && !options.yes
        && !options.dry_run
        && io::stdin().is_terminal()
        && io::stdout().is_terminal();
    let launch_after = options.launch && options.action == Action::Install && !options.dry_run;
    let launch_env = env.clone();

    let code = if interactive {
        match tui::run(env, payload::embedded()) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("error: {error}");
                1
            }
        }
    } else {
        cli::run(
            &options,
            &env,
            payload::embedded(),
            &mut io::stdin().lock(),
            &mut io::stdout().lock(),
            &mut io::stderr().lock(),
        )
    };

    // Start myTerm again even when the install failed: then it is the previous
    // version that opens, which is what the person expects after an update.
    if launch_after {
        launch::launch(&launch_env);
    }
    ExitCode::from(code as u8)
}
