//! Glue between the window and the `myterm-update` crate: background checks,
//! the download, and the files an update leaves on disk.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use myterm_core::update::{plain_notes, Offer, UpdateKey, Version};
use myterm_core::Config;
use myterm_update::install::{clean_dir, download_installer, installed_prefix};
use myterm_update::{check, Available, Outcome, Request, Source, State, UreqHttp};
use winit::event_loop::EventLoopProxy;
use winit::keyboard::{Key, NamedKey};

use crate::terminal::UserEvent;

/// The version this binary is.
pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate version is X.Y.Z")
}

/// Where updating keeps its files. They sit in the user's own config folder so
/// no other user can plant files there. Only `download` is ever emptied: the
/// state (skipped version, last check) and the log live beside it.
#[derive(Debug, PartialEq)]
struct Paths {
    state: PathBuf,
    log: PathBuf,
    download: PathBuf,
}

fn paths_in(config_dir: &Path) -> Paths {
    let dir = config_dir.join("update");
    Paths {
        state: dir.join("state.json"),
        log: dir.join("update.log"),
        download: dir.join("download"),
    }
}

fn paths() -> Paths {
    let config = Config::default_path();
    paths_in(config.parent().unwrap_or_else(|| Path::new(".")))
}

fn state_path() -> PathBuf {
    paths().state
}

pub fn log_path() -> PathBuf {
    paths().log
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Whether the background check may run: not switched off in the
/// configuration or the environment.
pub fn background_check_enabled(config: &Config, env: impl Fn(&str) -> Option<String>) -> bool {
    config.update.check && env("MYTERM_NO_UPDATE_CHECK").is_none_or(|v| v.is_empty() || v == "0")
}

/// Remember that the user skipped `version`.
pub fn remember_skip(version: Version) {
    let mut state = State::load(&state_path());
    state.skipped = Some(version);
    let _ = state.save(&state_path());
}

/// Where this copy of myTerm was installed by the installer, if it was.
pub fn install_prefix() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    installed_prefix(&exe, std::env::consts::OS, &|path| path.exists())
}

/// What the update screen shows for `found`.
pub fn offer_for(found: &Available, open_panes: usize, prefix: &Option<PathBuf>) -> Offer {
    Offer {
        version: found.release.version,
        current: current_version(),
        notes: plain_notes(&found.release.notes),
        open_panes,
        installable: found.installer.is_some() && prefix.is_some(),
        page: found.release.page.clone(),
    }
}

/// Look for a new version without blocking the window. A manual check ignores
/// the daily limit and the skipped version, and reports every outcome.
pub fn spawn_check(proxy: EventLoopProxy<UserEvent>, manual: bool) {
    std::thread::spawn(move || {
        let source = Source::from_env(|name| std::env::var(name).ok());
        let mut state = State::load(&state_path());
        let request = Request {
            current: current_version(),
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            now: now(),
            force: manual,
        };
        let event = match check(&UreqHttp, &source, &mut state, &request) {
            Ok(outcome) => {
                let _ = state.save(&state_path());
                match outcome {
                    Outcome::Available(found) => Some(UserEvent::UpdateFound(Box::new(found))),
                    Outcome::UpToDate if manual => Some(UserEvent::UpdateUpToDate),
                    _ => None,
                }
            }
            Err(error) if manual => Some(UserEvent::UpdateCheckFailed(error.to_string())),
            // A background check that cannot reach the server stays quiet.
            Err(_) => None,
        };
        if let Some(event) = event {
            let _ = proxy.send_event(event);
        }
    });
}

/// Download and verify the installer without blocking the window.
pub fn spawn_download(proxy: EventLoopProxy<UserEvent>, found: Available) {
    std::thread::spawn(move || {
        let event = match &found.installer {
            None => UserEvent::UpdateDownloadFailed(
                "this release has no installer for your system".to_string(),
            ),
            Some((installer, checksum)) => {
                let source = Source::from_env(|name| std::env::var(name).ok());
                let dir = paths().download;
                clean_dir(&dir);
                match download_installer(&UreqHttp, &source, installer, checksum, &dir) {
                    Ok(path) => UserEvent::UpdateDownloaded(path),
                    Err(error) => UserEvent::UpdateDownloadFailed(error.to_string()),
                }
            }
        };
        let _ = proxy.send_event(event);
    });
}

/// The update-screen key for a keyboard key, if it is one the screen uses.
pub fn update_key(key: &Key) -> Option<UpdateKey> {
    match key {
        Key::Named(NamedKey::Enter) => Some(UpdateKey::Enter),
        Key::Named(NamedKey::Escape) => Some(UpdateKey::Escape),
        Key::Named(NamedKey::ArrowUp) => Some(UpdateKey::Up),
        Key::Named(NamedKey::ArrowDown) => Some(UpdateKey::Down),
        Key::Character(text) => match text.to_ascii_lowercase().as_str() {
            // Y and N answer the "update now?" question like Enter and Esc.
            "y" => Some(UpdateKey::Enter),
            "n" => Some(UpdateKey::Escape),
            "s" => Some(UpdateKey::Skip),
            "l" => Some(UpdateKey::Later),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myterm_update::{Asset, Release};

    fn found(installer: bool) -> Available {
        let asset = |name: &str| Asset {
            name: name.into(),
            url: format!("https://x/{name}"),
        };
        Available {
            release: Release {
                version: Version::parse("0.2.0").unwrap(),
                tag: "v0.2.0".into(),
                notes: "## New\n* feat: tabs".into(),
                page: "https://x/page".into(),
                assets: vec![],
            },
            installer: installer.then(|| (asset("i"), asset("i.sha256"))),
        }
    }

    #[test]
    fn cleaning_the_download_folder_cannot_touch_the_state_or_the_log() {
        let p = paths_in(Path::new("/cfg/myterm"));
        assert_eq!(p.download, Path::new("/cfg/myterm/update/download"));
        assert!(!p.state.starts_with(&p.download));
        assert!(!p.log.starts_with(&p.download));
        assert_eq!(p.state.parent(), p.log.parent());
    }

    #[test]
    fn the_offer_carries_the_versions_notes_and_pane_count() {
        let offer = offer_for(&found(true), 3, &Some(PathBuf::from("/p")));
        assert_eq!(offer.version, Version::parse("0.2.0").unwrap());
        assert_eq!(offer.current, current_version());
        assert_eq!(offer.open_panes, 3);
        assert_eq!(offer.page, "https://x/page");
        assert!(!offer.notes.is_empty());
        assert!(offer.installable);
    }

    #[test]
    fn an_update_in_place_needs_both_an_installer_and_an_installed_copy() {
        assert!(!offer_for(&found(false), 1, &Some(PathBuf::from("/p"))).installable);
        assert!(!offer_for(&found(true), 1, &None).installable);
        assert!(!offer_for(&found(false), 1, &None).installable);
    }

    #[test]
    fn the_background_check_obeys_the_config_and_the_environment() {
        let on = Config::default();
        let mut off = Config::default();
        off.update.check = false;
        let none = |_: &str| None;
        assert!(background_check_enabled(&on, none));
        assert!(!background_check_enabled(&off, none));
        assert!(!background_check_enabled(&on, |_| Some("1".into())));
        assert!(background_check_enabled(&on, |_| Some("0".into())));
        assert!(background_check_enabled(&on, |_| Some(String::new())));
    }

    #[test]
    fn keys_map_to_the_update_screen_in_either_case() {
        let ch = |s: &str| Key::Character(s.into());
        assert_eq!(
            update_key(&Key::Named(NamedKey::Enter)),
            Some(UpdateKey::Enter)
        );
        assert_eq!(
            update_key(&Key::Named(NamedKey::Escape)),
            Some(UpdateKey::Escape)
        );
        assert_eq!(
            update_key(&Key::Named(NamedKey::ArrowUp)),
            Some(UpdateKey::Up)
        );
        assert_eq!(
            update_key(&Key::Named(NamedKey::ArrowDown)),
            Some(UpdateKey::Down)
        );
        assert_eq!(update_key(&ch("s")), Some(UpdateKey::Skip));
        assert_eq!(update_key(&ch("S")), Some(UpdateKey::Skip));
        assert_eq!(update_key(&ch("l")), Some(UpdateKey::Later));
        assert_eq!(update_key(&ch("y")), Some(UpdateKey::Enter));
        assert_eq!(update_key(&ch("Y")), Some(UpdateKey::Enter));
        assert_eq!(update_key(&ch("n")), Some(UpdateKey::Escape));
        assert_eq!(update_key(&ch("x")), None);
        assert_eq!(update_key(&Key::Named(NamedKey::Tab)), None);
    }
}
