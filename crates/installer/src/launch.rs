//! What an update needs from the installer: wait for myTerm to exit, then
//! start it again.

use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use crate::plan::{install_root, Env, Os};

/// Block until `reader` reaches end of input, or `timeout` passes. Returns
/// whether it ended. myTerm keeps the other end of a pipe open while it runs,
/// so this is how the installer waits for it to exit.
pub fn wait_until_closed(mut reader: impl Read + Send + 'static, timeout: Duration) -> bool {
    let (done, ended) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 256];
        // Anything read is noise; a read error means the pipe is gone, which is
        // the same as closed. The thread is left behind on a timeout: the
        // process is about to exit anyway.
        while matches!(reader.read(&mut buffer), Ok(n) if n > 0) {}
        let _ = done.send(());
    });
    ended.recv_timeout(timeout).is_ok()
}

/// The program and arguments that start the installed myTerm.
pub fn launch_command(env: &Env) -> (PathBuf, Vec<OsString>) {
    let root = install_root(env);
    match env.os {
        Os::Linux => (root.join("bin").join("myterm"), Vec::new()),
        Os::MacOs => (PathBuf::from("open"), vec![root.into_os_string()]),
        Os::Windows => (root.join("myterm.exe"), Vec::new()),
    }
}

/// Start myTerm if it is installed, without waiting for it. Returns whether
/// something was started.
pub fn launch(env: &Env) -> bool {
    let installed = match env.os {
        Os::MacOs => install_root(env).exists(),
        _ => launch_command(env).0.exists(),
    };
    if !installed {
        return false;
    }
    let (program, args) = launch_command(env);
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn env(os: Os, prefix: Option<&str>) -> Env {
        Env {
            os,
            home: PathBuf::from("/home/u"),
            local_app_data: Some(PathBuf::from("/lad")),
            app_data: None,
            prefix: prefix.map(PathBuf::from),
        }
    }

    /// A reader that blocks until its sender is dropped, like a pipe whose
    /// writer is still open.
    struct Pipe(mpsc::Receiver<()>);
    impl Read for Pipe {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Ok(0)
        }
    }

    #[test]
    fn input_that_is_already_closed_ends_the_wait_at_once() {
        assert!(wait_until_closed(
            Cursor::new(Vec::new()),
            Duration::from_secs(5)
        ));
    }

    #[test]
    fn data_before_the_end_is_read_and_ignored() {
        assert!(wait_until_closed(
            Cursor::new(b"noise".to_vec()),
            Duration::from_secs(5)
        ));
    }

    #[test]
    fn a_pipe_that_stays_open_times_out_and_closing_it_ends_the_wait() {
        let (tx, rx) = mpsc::channel::<()>();
        assert!(
            !wait_until_closed(Pipe(rx), Duration::from_millis(150)),
            "myTerm is still running"
        );
        let (tx2, rx2) = mpsc::channel::<()>();
        let waiter =
            std::thread::spawn(move || wait_until_closed(Pipe(rx2), Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(100));
        drop(tx2);
        assert!(waiter.join().unwrap());
        drop(tx);
    }

    #[test]
    fn each_system_starts_the_copy_the_installer_placed() {
        let (program, args) = launch_command(&env(Os::Linux, None));
        assert_eq!(
            (program, args),
            (PathBuf::from("/home/u/.local/bin/myterm"), vec![])
        );

        let (program, args) = launch_command(&env(Os::Linux, Some("/opt/x")));
        assert_eq!(program, PathBuf::from("/opt/x/bin/myterm"));
        assert!(args.is_empty());

        let (program, args) = launch_command(&env(Os::MacOs, None));
        assert_eq!(program, PathBuf::from("open"));
        // Built with `join`, so the separator is the platform's own.
        let app = PathBuf::from("/home/u")
            .join("Applications")
            .join("myTerm.app");
        assert_eq!(args, vec![app.into_os_string()]);

        let (program, args) = launch_command(&env(Os::MacOs, Some("/Apps")));
        assert_eq!(
            (program, args),
            (
                PathBuf::from("open"),
                vec![PathBuf::from("/Apps").join("myTerm.app").into_os_string()]
            )
        );

        let (program, args) = launch_command(&env(Os::Windows, None));
        assert_eq!(
            program,
            PathBuf::from("/lad")
                .join("Programs")
                .join("myTerm")
                .join("myterm.exe")
        );
        assert!(args.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn launching_runs_the_installed_binary_and_does_not_wait_for_it() {
        use std::io::Write;
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("myterm-launch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let bin = dir.join("bin/myterm");
        let mut f = std::fs::File::create(&bin).unwrap();
        writeln!(
            f,
            "#!/bin/sh\nsleep 0.3\necho started > \"{}/started\"",
            dir.display()
        )
        .unwrap();
        drop(f);
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let started = std::time::Instant::now();
        assert!(launch(&env(Os::Linux, Some(dir.to_str().unwrap()))));
        assert!(
            started.elapsed() < Duration::from_millis(250),
            "launch must not wait for myTerm to exit"
        );
        for _ in 0..40 {
            if dir.join("started").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(dir.join("started").exists(), "the binary did run");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn nothing_is_launched_when_myterm_is_not_there() {
        let dir = std::env::temp_dir().join(format!("myterm-nolaunch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!launch(&env(Os::Linux, Some(dir.to_str().unwrap()))));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
