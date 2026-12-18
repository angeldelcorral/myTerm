//! ble.sh, the Bash line editor that adds autocomplete and syntax highlighting.
//!
//! The installer can build it into `~/.local` (no admin rights) and wire it
//! into `~/.bashrc` with two marked blocks: one at the top that loads it
//! without attaching, one at the end that attaches it. Every function takes
//! the home directory as an argument so it can be tested in a temporary one.

use std::path::{Path, PathBuf};

use crate::shellsetup::Cmd;

/// First line of the block added at the top of `~/.bashrc`; also how a repeat
/// is noticed.
pub const HEAD_MARKER: &str =
    "# --- ble.sh autocomplete, added by the myTerm installer: loaded first ---";
const TAIL_MARKER: &str =
    "# --- ble.sh: attach (keep this last), added by the myTerm installer ---";

/// Tools `make install` needs on top of the shell itself.
const TOOLS: &[&str] = &["git", "make", "gawk"];

/// Where a user-level install puts `ble.sh`, relative to the home directory.
pub const USER_INSTALL: &str = ".local/share/blesh/ble.sh";

/// System-wide locations a package manager uses.
const SYSTEM_INSTALLS: &[&str] = &["/usr/share/blesh/ble.sh", "/usr/local/share/blesh/ble.sh"];

/// What this machine already has.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Detected {
    /// The `ble.sh` file of an existing install, whoever made it.
    pub installed: Option<PathBuf>,
    /// Build tools missing from `PATH`; only matters when nothing is installed.
    pub missing: Vec<&'static str>,
}

/// An existing `ble.sh`: the user-level one first, then the system ones.
pub fn installed_at(home: &Path) -> Option<PathBuf> {
    std::iter::once(home.join(USER_INSTALL))
        .chain(SYSTEM_INSTALLS.iter().map(PathBuf::from))
        .find(|path| path.is_file())
}

fn on_path(tool: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(tool).is_file()))
}

pub fn detect(home: &Path) -> Detected {
    Detected {
        installed: installed_at(home),
        missing: TOOLS.iter().copied().filter(|t| !on_path(t)).collect(),
    }
}

/// Whether a `~/.bashrc` already mentions ble.sh, so it is not offered again.
pub fn configured(bashrc: &str) -> bool {
    bashrc.contains("ble.sh")
}

/// The documented build, in a scratch directory that is always removed.
pub fn install_command() -> Cmd {
    Cmd {
        label: "Install ble.sh".to_string(),
        command: "d=\"$(mktemp -d)\" && git clone --recursive --depth 1 --shallow-submodules \
                  https://github.com/akinomyoga/ble.sh.git \"$d/ble.sh\" && \
                  make -C \"$d/ble.sh\" install PREFIX=\"$HOME/.local\"; \
                  r=$?; rm -rf \"$d\"; exit $r"
            .to_string(),
    }
}

/// `path` as it is written in `~/.bashrc`: under `$HOME` when it can be.
fn shell_path(home: &Path, path: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("\"$HOME/{}\"", rest.display()),
        Err(_) => format!("\"{}\"", path.display()),
    }
}

/// `bashrc` with ble.sh loaded at the top and attached at the end. Text that
/// already carries the head marker is returned unchanged.
pub fn with_blesh(bashrc: &str, home: &Path, blesh: &Path) -> String {
    if bashrc.contains(HEAD_MARKER) {
        return bashrc.to_string();
    }
    let path = shell_path(home, blesh);
    let mut out =
        format!("{HEAD_MARKER}\n[[ $- == *i* && -r {path} ]] && source {path} --noattach\n\n");
    out.push_str(bashrc);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!(
        "\n{TAIL_MARKER}\n[[ ! ${{BLE_VERSION-}} ]] || ble-attach\n"
    ));
    out
}

/// Wire ble.sh into `~/.bashrc`. `Ok(false)` means it already was.
pub fn enable(home: &Path, blesh: &Path) -> Result<bool, String> {
    let path = home.join(".bashrc");
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("~/.bashrc: {e}")),
    };
    let text = with_blesh(&existing, home, blesh);
    if text == existing {
        return Ok(false);
    }
    std::fs::write(&path, text).map_err(|e| format!("~/.bashrc: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("myterm-blesh-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_blocks_go_around_the_existing_bashrc_and_keep_it_intact() {
        let h = Path::new("/home/u");
        let out = with_blesh(
            "# mine\nalias a=b\n",
            h,
            &h.join(".local/share/blesh/ble.sh"),
        );
        assert!(out.starts_with(HEAD_MARKER), "{out}");
        assert!(out.contains("# mine\nalias a=b\n"), "{out}");
        assert!(
            out.contains(
                "[[ $- == *i* && -r \"$HOME/.local/share/blesh/ble.sh\" ]] && source \
                 \"$HOME/.local/share/blesh/ble.sh\" --noattach"
            ),
            "{out}"
        );
        assert!(
            out.trim_end()
                .ends_with("[[ ! ${BLE_VERSION-} ]] || ble-attach"),
            "the attach line must be the last one: {out}"
        );
    }

    #[test]
    fn a_system_install_is_referenced_by_its_absolute_path() {
        let out = with_blesh(
            "",
            Path::new("/home/u"),
            Path::new("/usr/share/blesh/ble.sh"),
        );
        assert!(
            out.contains("source \"/usr/share/blesh/ble.sh\" --noattach"),
            "{out}"
        );
    }

    #[test]
    fn enabling_twice_changes_nothing_the_second_time() {
        let h = home();
        std::fs::write(h.join(".bashrc"), "alias a=b").unwrap();
        let ble = h.join(USER_INSTALL);
        assert_eq!(enable(&h, &ble), Ok(true));
        let once = std::fs::read_to_string(h.join(".bashrc")).unwrap();
        assert_eq!(enable(&h, &ble), Ok(false));
        assert_eq!(std::fs::read_to_string(h.join(".bashrc")).unwrap(), once);
        assert_eq!(once.matches("--noattach").count(), 1);
        std::fs::remove_dir_all(h).unwrap();
    }

    #[test]
    fn a_missing_bashrc_is_created() {
        let h = home();
        assert_eq!(enable(&h, &h.join(USER_INSTALL)), Ok(true));
        assert!(std::fs::read_to_string(h.join(".bashrc"))
            .unwrap()
            .contains("ble-attach"));
        std::fs::remove_dir_all(h).unwrap();
    }

    #[test]
    fn a_user_install_is_found_under_home() {
        let h = home();
        assert_eq!(installed_at(&h).filter(|p| p.starts_with(&h)), None);
        std::fs::create_dir_all(h.join(".local/share/blesh")).unwrap();
        std::fs::write(h.join(USER_INSTALL), "").unwrap();
        assert_eq!(installed_at(&h), Some(h.join(USER_INSTALL)));
        std::fs::remove_dir_all(h).unwrap();
    }

    #[test]
    fn a_bashrc_that_mentions_ble_sh_counts_as_configured() {
        assert!(configured("source /usr/share/blesh/ble.sh --noattach\n"));
        assert!(!configured("alias a=b\n"));
    }

    #[test]
    fn the_install_command_cleans_up_its_scratch_directory() {
        let cmd = install_command().command;
        assert!(cmd.contains("make -C"), "{cmd}");
        assert!(cmd.contains("PREFIX=\"$HOME/.local\""), "{cmd}");
        assert!(cmd.contains("rm -rf \"$d\""), "{cmd}");
        assert!(
            cmd.ends_with("exit $r"),
            "the build's status is kept: {cmd}"
        );
    }
}
