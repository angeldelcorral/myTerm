use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::process::ExitCode;

use myterm_installer::cli::{self, Action};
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

    // A person at a terminal gets the interactive screens; scripts, `--yes`
    // and `--dry-run` keep the plain text flow.
    let interactive = options.action == Action::Install
        && !options.yes
        && !options.dry_run
        && io::stdin().is_terminal()
        && io::stdout().is_terminal();
    if interactive {
        return match tui::run(env, payload::embedded()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::from(1)
            }
        };
    }

    let code = cli::run(
        &options,
        &env,
        payload::embedded(),
        &mut io::stdin().lock(),
        &mut io::stdout().lock(),
        &mut io::stderr().lock(),
    );
    ExitCode::from(code as u8)
}
