//! Downloading a verified installer, finding where myTerm is installed, and
//! handing over to the installer.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use sha2::{Digest, Sha256};

use crate::{Asset, Http, Source, UpdateError};

/// Largest installer accepted.
const MAX_INSTALLER: usize = 128 * 1024 * 1024;

/// The hash a checksum file (`<sha256>  <name>`) gives for `name`.
pub fn parse_checksum(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let (hash, file) = (fields.next()?, fields.next()?);
        let listed = file.strip_prefix('*').unwrap_or(file);
        let well_formed = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        (fields.next().is_none() && listed == name && well_formed).then(|| hash.to_lowercase())
    })
}

/// A file name that cannot leave the directory it is saved in.
fn safe_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Download `installer` into `dir` and check it against `checksum`. The file
/// exists only when the checksum matched; anything else leaves `dir` as it was.
pub fn download_installer(
    http: &dyn Http,
    source: &Source,
    installer: &Asset,
    checksum: &Asset,
    dir: &Path,
) -> Result<PathBuf, UpdateError> {
    // Everything is checked before the first request leaves.
    if !safe_name(&installer.name) {
        return Err(UpdateError::BadResponse(format!(
            "unsafe installer name: {:?}",
            installer.name
        )));
    }
    for url in [&installer.url, &checksum.url] {
        if !source.trusts(url) {
            return Err(UpdateError::UntrustedUrl(url.clone()));
        }
    }
    let listing = http.get(&checksum.url, 4096)?;
    let expected =
        parse_checksum(&String::from_utf8_lossy(&listing), &installer.name).ok_or_else(|| {
            UpdateError::BadResponse(format!(
                "the checksum file does not list {}",
                installer.name
            ))
        })?;
    let bytes = http.get(&installer.url, MAX_INSTALLER)?;
    if hex(&Sha256::digest(&bytes)) != expected {
        return Err(UpdateError::ChecksumMismatch);
    }

    let io = |err: std::io::Error| UpdateError::Io(err.to_string());
    std::fs::create_dir_all(dir).map_err(io)?;
    let temp = dir.join(format!("{}.part", installer.name));
    let target = dir.join(&installer.name);
    let saved = std::fs::write(&temp, &bytes)
        .and_then(|()| make_private_executable(&temp))
        .and_then(|()| std::fs::rename(&temp, &target));
    if let Err(err) = saved {
        let _ = std::fs::remove_file(&temp);
        return Err(io(err));
    }
    Ok(target)
}

#[cfg(unix)]
fn make_private_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn make_private_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// The directory the installer was given with `--prefix` when it installed the
/// myTerm at `exe`, or `None` when this copy was not put there by the installer.
/// `exists` tells whether a path exists, so tests need no disk.
pub fn installed_prefix(exe: &Path, os: &str, exists: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let name_is = |path: &Path, wanted: &str| {
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(wanted))
    };
    match os {
        "linux" => {
            let bin = exe.parent()?;
            let prefix = bin.parent()?;
            (name_is(exe, "myterm")
                && name_is(bin, "bin")
                && exists(&prefix.join("share/applications/myterm.desktop")))
            .then(|| prefix.to_path_buf())
        }
        "macos" => {
            let contents = exe.parent()?.parent()?;
            let app = contents.parent()?;
            (name_is(exe, "myterm")
                && name_is(exe.parent()?, "MacOS")
                && name_is(contents, "Contents")
                && name_is(app, "myTerm.app")
                && exists(&contents.join("Info.plist")))
            .then(|| app.parent().map(Path::to_path_buf))?
        }
        "windows" => {
            let dir = exe.parent()?;
            (name_is(exe, "myterm.exe")
                && name_is(dir, "myTerm")
                && exists(&dir.join("myterm.ico")))
            .then(|| dir.parent().map(Path::to_path_buf))?
        }
        _ => None,
    }
}

/// Arguments that make the installer wait for myTerm to close, install into
/// `prefix`, and start myTerm again.
pub fn handoff_args(prefix: &Path) -> Vec<OsString> {
    vec![
        "--yes".into(),
        "--prefix".into(),
        prefix.as_os_str().to_owned(),
        "--after-exit".into(),
        "--launch".into(),
    ]
}

/// Start the installer detached. Its standard input is a pipe that stays open
/// while this process lives: the installer waits until it closes, which is when
/// myTerm has exited. Its output goes to `log`.
pub fn spawn_handoff(installer: &Path, prefix: &Path, log: &Path) -> Result<Child, UpdateError> {
    let io = |err: std::io::Error| UpdateError::Io(err.to_string());
    if let Some(parent) = log.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let log_file = std::fs::File::create(log).map_err(io)?;
    let mut command = Command::new(installer);
    command
        .args(handoff_args(prefix))
        .stdin(Stdio::piped())
        .stdout(log_file.try_clone().map_err(io)?)
        .stderr(log_file);
    // Leave this process's group so closing myTerm does not take it along.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    command
        .spawn()
        .map_err(|err| UpdateError::Io(format!("could not start the installer: {err}")))
}

/// Remove what an earlier update left in `dir`.
pub fn clean_dir(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use sha2::{Digest, Sha256};

    use super::*;
    use crate::testing::Fake;

    const NAME: &str = "myterm-installer-linux-x86_64";
    const BASE: &str = "https://github.com/angeldelcorral/myTerm/releases/download/v0.2.0";

    fn sha(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
    fn asset(name: &str, base: &str) -> Asset {
        Asset {
            name: name.to_string(),
            url: format!("{base}/{name}"),
        }
    }
    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("myterm-install-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    // ---- checksum files ----

    #[test]
    fn a_checksum_line_gives_the_hash_for_that_name() {
        let hash = "a".repeat(64);
        assert_eq!(
            parse_checksum(&format!("{hash}  {NAME}\n"), NAME),
            Some(hash.clone())
        );
        assert_eq!(
            parse_checksum(&format!("{hash} *{NAME}"), NAME),
            Some(hash.clone()),
            "binary-mode marker"
        );
        assert_eq!(
            parse_checksum(&format!("{}  {NAME}", hash.to_uppercase()), NAME),
            Some(hash.clone()),
            "case is normalised"
        );
        let two = format!("{}  other\n{hash}  {NAME}\n", "b".repeat(64));
        assert_eq!(
            parse_checksum(&two, NAME),
            Some(hash),
            "the line for this name wins"
        );
    }

    #[test]
    fn a_checksum_for_another_file_or_a_malformed_hash_is_nothing() {
        let hash = "a".repeat(64);
        assert_eq!(parse_checksum(&format!("{hash}  other-file"), NAME), None);
        assert_eq!(
            parse_checksum(&format!("{}  {NAME}", "a".repeat(63)), NAME),
            None
        );
        assert_eq!(
            parse_checksum(&format!("{}  {NAME}", "z".repeat(64)), NAME),
            None
        );
        assert_eq!(
            parse_checksum(&hash, NAME),
            None,
            "a bare hash does not say what it is for"
        );
        assert_eq!(parse_checksum("", NAME), None);
    }

    // ---- downloading ----

    #[test]
    fn a_matching_download_is_saved_executable_in_the_directory() {
        let dir = scratch("ok");
        let body = b"INSTALLER BYTES";
        let fake = Fake::default().with(&format!("{BASE}/{NAME}"), body).with(
            &format!("{BASE}/{NAME}.sha256"),
            format!("{}  {NAME}\n", sha(body)).as_bytes(),
        );
        let path = download_installer(
            &fake,
            &Source::github(),
            &asset(NAME, BASE),
            &asset(&format!("{NAME}.sha256"), BASE),
            &dir,
        )
        .unwrap();
        assert_eq!(path, dir.join(NAME));
        assert_eq!(std::fs::read(&path).unwrap(), body);
        assert_eq!(
            files(&dir),
            vec![NAME.to_string()],
            "no temporary file is left behind"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_download_that_does_not_match_its_checksum_is_discarded() {
        let dir = scratch("bad");
        let fake = Fake::default()
            .with(&format!("{BASE}/{NAME}"), b"TAMPERED")
            .with(
                &format!("{BASE}/{NAME}.sha256"),
                format!("{}  {NAME}\n", sha(b"GENUINE")).as_bytes(),
            );
        let err = download_installer(
            &fake,
            &Source::github(),
            &asset(NAME, BASE),
            &asset(&format!("{NAME}.sha256"), BASE),
            &dir,
        )
        .unwrap_err();
        assert_eq!(err, UpdateError::ChecksumMismatch);
        assert!(files(&dir).is_empty(), "nothing left: {:?}", files(&dir));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_checksum_file_that_does_not_name_the_installer_stops_the_update() {
        let dir = scratch("nameless");
        let body = b"BYTES";
        let fake = Fake::default().with(&format!("{BASE}/{NAME}"), body).with(
            &format!("{BASE}/{NAME}.sha256"),
            format!("{}  something-else\n", sha(body)).as_bytes(),
        );
        let err = download_installer(
            &fake,
            &Source::github(),
            &asset(NAME, BASE),
            &asset(&format!("{NAME}.sha256"), BASE),
            &dir,
        )
        .unwrap_err();
        assert!(matches!(err, UpdateError::BadResponse(_)), "{err:?}");
        assert!(files(&dir).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn addresses_outside_the_trusted_prefix_are_refused_without_any_request() {
        let dir = scratch("untrusted");
        let fake = Fake::default();
        let evil = "https://evil.example/releases/download/v0.2.0";
        let good = asset(&format!("{NAME}.sha256"), BASE);
        let e1 = download_installer(&fake, &Source::github(), &asset(NAME, evil), &good, &dir)
            .unwrap_err();
        assert!(matches!(e1, UpdateError::UntrustedUrl(_)), "{e1:?}");
        let e2 = download_installer(
            &fake,
            &Source::github(),
            &asset(NAME, BASE),
            &asset(&format!("{NAME}.sha256"), evil),
            &dir,
        )
        .unwrap_err();
        assert!(matches!(e2, UpdateError::UntrustedUrl(_)), "{e2:?}");
        assert!(
            fake.calls.borrow().is_empty(),
            "no request may leave for an untrusted address"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_asset_name_that_could_escape_the_directory_is_refused() {
        let dir = scratch("traversal");
        for name in ["../evil", "a/b", "a\\b", "..", ".", ""] {
            let fake = Fake::default();
            let err = download_installer(
                &fake,
                &Source::github(),
                &Asset {
                    name: name.to_string(),
                    url: format!("{BASE}/x"),
                },
                &asset(&format!("{NAME}.sha256"), BASE),
                &dir,
            )
            .unwrap_err();
            assert!(
                matches!(err, UpdateError::BadResponse(_)),
                "{name:?}: {err:?}"
            );
            assert!(fake.calls.borrow().is_empty(), "{name:?}");
        }
        assert!(files(&dir).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_request_leaves_the_directory_as_it_was() {
        let dir = scratch("neterr");
        let fake = Fake::default()
            .with(
                &format!("{BASE}/{NAME}.sha256"),
                format!("{}  {NAME}\n", sha(b"x")).as_bytes(),
            )
            .failing(
                &format!("{BASE}/{NAME}"),
                UpdateError::Network("reset".into()),
            );
        let err = download_installer(
            &fake,
            &Source::github(),
            &asset(NAME, BASE),
            &asset(&format!("{NAME}.sha256"), BASE),
            &dir,
        )
        .unwrap_err();
        assert_eq!(err, UpdateError::Network("reset".into()));
        assert!(files(&dir).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    // ---- where myTerm is installed ----

    fn only(paths: &'static [&'static str]) -> impl Fn(&Path) -> bool {
        move |p: &Path| paths.iter().any(|x| Path::new(x) == p)
    }

    #[test]
    fn linux_is_installed_when_the_launcher_entry_sits_beside_bin() {
        let exists = only(&["/home/u/.local/share/applications/myterm.desktop"]);
        assert_eq!(
            installed_prefix(Path::new("/home/u/.local/bin/myterm"), "linux", &exists),
            Some(PathBuf::from("/home/u/.local"))
        );
        assert_eq!(
            installed_prefix(Path::new("/usr/bin/myterm"), "linux", &exists),
            None,
            "a distro package is not ours"
        );
        assert_eq!(
            installed_prefix(
                Path::new("/home/u/src/myTerm/target/debug/myterm"),
                "linux",
                &exists
            ),
            None,
            "a development build is not an install"
        );
        assert_eq!(
            installed_prefix(Path::new("/home/u/.local/bin/other"), "linux", &exists),
            None
        );
        assert_eq!(
            installed_prefix(Path::new("/home/u/.local/bin/myterm"), "linux", &only(&[])),
            None,
            "no launcher entry, no proof"
        );
    }

    #[test]
    fn macos_is_installed_inside_an_app_bundle() {
        let exists = only(&["/Users/u/Applications/myTerm.app/Contents/Info.plist"]);
        let exe = Path::new("/Users/u/Applications/myTerm.app/Contents/MacOS/myterm");
        assert_eq!(
            installed_prefix(exe, "macos", &exists),
            Some(PathBuf::from("/Users/u/Applications"))
        );
        assert_eq!(
            installed_prefix(
                Path::new("/Users/u/src/target/release/myterm"),
                "macos",
                &exists
            ),
            None
        );
        assert_eq!(installed_prefix(exe, "macos", &only(&[])), None);
    }

    #[test]
    fn windows_is_installed_in_a_myterm_folder_with_its_icon() {
        let exists = only(&["C:/Users/u/AppData/Local/Programs/myTerm/myterm.ico"]);
        let exe = Path::new("C:/Users/u/AppData/Local/Programs/myTerm/myterm.exe");
        assert_eq!(
            installed_prefix(exe, "windows", &exists),
            Some(PathBuf::from("C:/Users/u/AppData/Local/Programs"))
        );
        assert_eq!(
            installed_prefix(
                Path::new("C:/src/target/release/myterm.exe"),
                "windows",
                &exists
            ),
            None
        );
        assert_eq!(installed_prefix(exe, "windows", &only(&[])), None);
    }

    #[test]
    fn an_unknown_system_is_never_installed() {
        assert_eq!(
            installed_prefix(Path::new("/x/bin/myterm"), "freebsd", &|_| true),
            None
        );
    }

    // ---- handing over ----

    #[test]
    fn the_installer_is_asked_to_wait_install_in_place_and_relaunch() {
        let args = handoff_args(Path::new("/p"));
        let expected: Vec<OsString> = ["--yes", "--prefix", "/p", "--after-exit", "--launch"]
            .iter()
            .map(OsString::from)
            .collect();
        assert_eq!(args, expected);
    }

    #[cfg(unix)]
    #[test]
    fn the_installer_waits_for_the_pipe_to_close_which_is_when_myterm_exits() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("handoff");
        let script = dir.join("fake-installer");
        std::fs::write(&script, "#!/bin/sh\ncat > /dev/null\necho \"ran with: $@\" > \"$(dirname \"$0\")/done\"\necho from-stdout\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        let log = dir.join("update.log");

        let mut child = spawn_handoff(&script, Path::new("/some/prefix"), &log).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(
            !dir.join("done").exists(),
            "it must wait while myTerm is still running"
        );
        drop(child.stdin.take());
        child.wait().unwrap();

        assert_eq!(
            std::fs::read_to_string(dir.join("done")).unwrap().trim(),
            "ran with: --yes --prefix /some/prefix --after-exit --launch"
        );
        assert!(
            std::fs::read_to_string(&log)
                .unwrap()
                .contains("from-stdout"),
            "its output is kept in the log"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_installer_is_an_error_and_not_a_panic() {
        let dir = scratch("nohandoff");
        let err =
            spawn_handoff(&dir.join("absent"), Path::new("/p"), &dir.join("log")).unwrap_err();
        assert!(matches!(err, UpdateError::Io(_)), "{err:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cleaning_removes_old_files_and_tolerates_a_missing_directory() {
        let dir = scratch("clean");
        std::fs::write(dir.join("old-installer"), b"x").unwrap();
        std::fs::write(dir.join("update.log"), b"x").unwrap();
        clean_dir(&dir);
        assert!(files(&dir).is_empty());
        clean_dir(&dir.join("not-there"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
