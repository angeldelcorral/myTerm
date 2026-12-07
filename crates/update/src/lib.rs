//! Looking up, downloading and handing over new myTerm releases.
//!
//! The network sits behind the [`Http`] trait so everything else is tested with
//! a fake. [`install`] downloads and verifies the installer and starts it;
//! this module decides whether there is an update worth announcing.

pub mod install;
mod net;

use std::path::Path;

use myterm_core::update::{installer_asset, is_newer, Version};

pub use net::UreqHttp;

/// Seconds between background checks.
pub const CHECK_INTERVAL_SECS: u64 = 24 * 60 * 60;

const GITHUB_API: &str = "https://api.github.com/repos/angeldelcorral/myTerm/releases/latest";
const GITHUB_DOWNLOADS: &str = "https://github.com/angeldelcorral/myTerm/releases/download/";

/// Largest release description accepted.
const MAX_RELEASE_JSON: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    Network(String),
    BadResponse(String),
    UntrustedUrl(String),
    ChecksumMismatch,
    Io(String),
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Network(m) => write!(f, "could not reach the update server: {m}"),
            Self::BadResponse(m) => write!(f, "the update server sent something unexpected: {m}"),
            Self::UntrustedUrl(u) => {
                write!(f, "refusing to download from an untrusted address: {u}")
            }
            Self::ChecksumMismatch => f.write_str(
                "the downloaded installer does not match its SHA-256 checksum; it was discarded",
            ),
            Self::Io(m) => write!(f, "could not save the update: {m}"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// A way to fetch a URL. `max_bytes` bounds the body.
pub trait Http {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, UpdateError>;
}

/// Where releases come from, and which download addresses are trusted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    api_latest: String,
    download_prefix: String,
}

impl Source {
    /// This project's GitHub releases.
    pub fn github() -> Self {
        Self {
            api_latest: GITHUB_API.to_string(),
            download_prefix: GITHUB_DOWNLOADS.to_string(),
        }
    }

    /// A server on this machine, for tests: `<base>/latest` and `<base>/download/`.
    pub fn local(base: &str) -> Self {
        Self {
            api_latest: format!("{base}/latest"),
            download_prefix: format!("{base}/download/"),
        }
    }

    /// GitHub, unless `MYTERM_UPDATE_SOURCE` names a loopback `http://` server.
    /// Anything else in the variable is ignored, so it cannot redirect updates
    /// to another machine.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Self {
        match get("MYTERM_UPDATE_SOURCE") {
            Some(base) if net::is_loopback_base(&base) => Self::local(&base),
            _ => Self::github(),
        }
    }

    pub fn api_latest(&self) -> &str {
        &self.api_latest
    }

    /// Whether `url` is an address this source may download from.
    pub fn trusts(&self, url: &str) -> bool {
        let Some(rest) = url.strip_prefix(&self.download_prefix) else {
            return false;
        };
        // A path that climbs out of the release directory is not under the prefix.
        !rest.is_empty() && !rest.split('/').any(|part| part == ".." || part == ".")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

/// A published release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub tag: String,
    /// The release description, Markdown.
    pub notes: String,
    /// The release page, to download by hand.
    pub page: String,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|asset| asset.name == name)
    }
}

/// Read the JSON GitHub returns for a release.
pub fn parse_release(json: &[u8]) -> Result<Release, UpdateError> {
    let bad = |what: &str| UpdateError::BadResponse(what.to_string());
    let value: serde_json::Value =
        serde_json::from_slice(json).map_err(|_| bad("the release is not valid JSON"))?;
    let tag = value
        .get("tag_name")
        .and_then(|tag| tag.as_str())
        .ok_or_else(|| bad("the release has no tag"))?;
    if ["draft", "prerelease"]
        .iter()
        .any(|flag| value.get(flag).and_then(|f| f.as_bool()) == Some(true))
    {
        return Err(bad("the release is not a stable release"));
    }
    let version = Version::parse(tag).ok_or_else(|| bad("the release tag is not a version"))?;
    let text = |key: &str| {
        value
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let assets = value
        .get("assets")
        .and_then(|assets| assets.as_array())
        .map(|assets| {
            assets
                .iter()
                .filter_map(|asset| {
                    Some(Asset {
                        name: asset.get("name")?.as_str()?.to_string(),
                        url: asset.get("browser_download_url")?.as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Release {
        version,
        tag: tag.to_string(),
        notes: text("body"),
        page: text("html_url"),
        assets,
    })
}

/// What is remembered between launches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    /// Unix seconds of the last successful check; 0 when there was none.
    pub last_check: u64,
    /// The version the user chose to skip.
    pub skipped: Option<Version>,
}

impl State {
    /// The saved state, or the default when the file is missing or unreadable.
    pub fn load(path: &Path) -> State {
        let Ok(text) = std::fs::read_to_string(path) else {
            return State::default();
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            return State::default();
        };
        let Some(last_check) = value.get("last_check").and_then(|v| v.as_u64()) else {
            return State::default();
        };
        let skipped = value
            .get("skipped")
            .and_then(|v| v.as_str())
            .and_then(Version::parse);
        State {
            last_check,
            skipped,
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), UpdateError> {
        let io = |err: std::io::Error| UpdateError::Io(err.to_string());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io)?;
        }
        let json = serde_json::json!({
            "last_check": self.last_check,
            "skipped": self.skipped.map(|v| v.to_string()),
        });
        // Write beside the file and rename, so a crash never leaves half a file.
        let temp = path.with_extension("tmp");
        std::fs::write(&temp, json.to_string()).map_err(io)?;
        std::fs::rename(&temp, path).map_err(io)
    }
}

pub struct Request<'a> {
    pub current: Version,
    /// `std::env::consts::OS` and `ARCH`.
    pub os: &'a str,
    pub arch: &'a str,
    /// Unix seconds.
    pub now: u64,
    /// A manual check: ignore the throttle and the skipped version.
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Available {
    pub release: Release,
    /// This platform's installer and its checksum file; `None` when the
    /// release does not carry them.
    pub installer: Option<(Asset, Asset)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Checked too recently; no request was made.
    Throttled,
    UpToDate,
    /// A newer version the user chose to skip.
    Skipped(Version),
    Available(Available),
}

/// Look for a newer release. On success `state.last_check` is updated; the
/// caller saves the state.
pub fn check(
    http: &dyn Http,
    source: &Source,
    state: &mut State,
    request: &Request<'_>,
) -> Result<Outcome, UpdateError> {
    let recent = request
        .now
        .checked_sub(state.last_check)
        .is_some_and(|since| since < CHECK_INTERVAL_SECS);
    if !request.force && state.last_check != 0 && recent {
        return Ok(Outcome::Throttled);
    }
    let body = http.get(source.api_latest(), MAX_RELEASE_JSON)?;
    let release = parse_release(&body)?;
    state.last_check = request.now;

    if !is_newer(request.current, release.version) {
        return Ok(Outcome::UpToDate);
    }
    if !request.force && state.skipped == Some(release.version) {
        return Ok(Outcome::Skipped(release.version));
    }
    let installer = installer_asset(request.os, request.arch).and_then(|name| {
        let installer = release.asset(name)?.clone();
        let checksum = release.asset(&format!("{name}.sha256"))?.clone();
        Some((installer, checksum))
    });
    Ok(Outcome::Available(Available { release, installer }))
}

#[cfg(test)]
pub(crate) mod testing {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;

    /// A canned server that remembers what was asked.
    #[derive(Default)]
    pub struct Fake {
        pub routes: HashMap<String, Result<Vec<u8>, UpdateError>>,
        pub calls: RefCell<Vec<String>>,
    }

    impl Fake {
        pub fn with(mut self, url: &str, body: &[u8]) -> Self {
            self.routes.insert(url.to_string(), Ok(body.to_vec()));
            self
        }
        pub fn failing(mut self, url: &str, error: UpdateError) -> Self {
            self.routes.insert(url.to_string(), Err(error));
            self
        }
    }

    impl Http for Fake {
        fn get(&self, url: &str, _max_bytes: usize) -> Result<Vec<u8>, UpdateError> {
            self.calls.borrow_mut().push(url.to_string());
            self.routes
                .get(url)
                .cloned()
                .unwrap_or_else(|| Err(UpdateError::Network(format!("no route to {url}"))))
        }
    }

    pub const BASE: &str = "https://github.com/angeldelcorral/myTerm/releases/download/v0.2.0";

    /// The JSON of a v0.2.0 release with every installer and its checksum.
    pub fn release_json() -> String {
        let assets: Vec<String> = [
            "myterm-installer-linux-x86_64",
            "myterm-installer-macos-arm64",
            "myterm-installer-macos-x86_64",
            "myterm-installer-windows-x86_64.exe",
        ]
        .iter()
        .flat_map(|name| [name.to_string(), format!("{name}.sha256")])
        .map(|name| format!(r#"{{"name":"{name}","browser_download_url":"{BASE}/{name}"}}"#))
        .collect();
        format!(
            r###"{{"tag_name":"v0.2.0","draft":false,"prerelease":false,"html_url":"https://github.com/angeldelcorral/myTerm/releases/tag/v0.2.0","body":"## What's Changed\n* feat: tabs","assets":[{}]}}"###,
            assets.join(",")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    const API: &str = "https://api.github.com/repos/angeldelcorral/myTerm/releases/latest";

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }
    fn request(current: &str, now: u64, force: bool) -> Request<'static> {
        Request {
            current: v(current),
            os: "linux",
            arch: "x86_64",
            now,
            force,
        }
    }
    fn server() -> Fake {
        Fake::default().with(API, release_json().as_bytes())
    }
    fn scratch() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "myterm-update-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // ---- reading a release ----

    #[test]
    fn a_release_is_read_with_its_notes_page_and_assets() {
        let r = parse_release(release_json().as_bytes()).unwrap();
        assert_eq!(r.version, v("0.2.0"));
        assert_eq!(r.tag, "v0.2.0");
        assert_eq!(r.notes, "## What's Changed\n* feat: tabs");
        assert_eq!(
            r.page,
            "https://github.com/angeldelcorral/myTerm/releases/tag/v0.2.0"
        );
        assert_eq!(r.assets.len(), 8);
        let a = r.asset("myterm-installer-linux-x86_64").unwrap();
        assert_eq!(a.url, format!("{BASE}/myterm-installer-linux-x86_64"));
        assert!(r.asset("nope").is_none());
    }

    #[test]
    fn a_release_without_notes_or_assets_still_reads() {
        let r = parse_release(br#"{"tag_name":"v1.0.0","body":null}"#).unwrap();
        assert_eq!(
            (r.notes.as_str(), r.page.as_str(), r.assets.len()),
            ("", "", 0)
        );
    }

    #[test]
    fn a_release_that_cannot_be_trusted_is_refused() {
        for bad in [
            &br#"{"body":"x"}"#[..],
            br#"{"tag_name":"nightly"}"#,
            br#"{"tag_name":"v1.0.0-rc1"}"#,
            br#"{"tag_name":"v1.0.0","draft":true}"#,
            br#"{"tag_name":"v1.0.0","prerelease":true}"#,
            br#"{"tag_name":7}"#,
            b"not json",
            b"",
            b"[]",
        ] {
            assert!(
                matches!(parse_release(bad), Err(UpdateError::BadResponse(_))),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
    }

    #[test]
    fn assets_with_missing_fields_are_ignored_not_fatal() {
        let r = parse_release(br#"{"tag_name":"v1.0.0","assets":[{"name":"a"},{"browser_download_url":"u"},{"name":"b","browser_download_url":"https://x/b"}]}"#).unwrap();
        assert_eq!(
            r.assets,
            vec![Asset {
                name: "b".into(),
                url: "https://x/b".into()
            }]
        );
    }

    // ---- where updates may come from ----

    #[test]
    fn github_is_the_default_and_trusts_only_this_projects_release_downloads() {
        let s = Source::github();
        assert_eq!(s.api_latest(), API);
        assert!(s.trusts(&format!("{BASE}/myterm-installer-linux-x86_64")));
        assert!(!s.trusts("https://github.com/someone-else/myTerm/releases/download/v0.2.0/x"));
        assert!(!s.trusts("https://github.com/angeldelcorral/myTerm/releases/download.evil.com/x"));
        assert!(!s.trusts("http://github.com/angeldelcorral/myTerm/releases/download/v0.2.0/x"));
        assert!(!s.trusts(
            "https://evil.com/https://github.com/angeldelcorral/myTerm/releases/download/"
        ));
        assert!(!s.trusts(""));
        assert!(
            !s.trusts(&format!("{BASE}/../../../evil/x")),
            "no climbing out of the release directory"
        );
        assert!(
            !s.trusts("https://github.com/angeldelcorral/myTerm/releases/download/"),
            "a directory is not a file"
        );
    }

    #[test]
    fn the_environment_can_only_point_at_this_machine() {
        let env = |value: &'static str| move |_: &str| Some(value.to_string());
        assert_eq!(Source::from_env(|_| None), Source::github());
        assert_eq!(
            Source::from_env(env("http://127.0.0.1:8080")),
            Source::local("http://127.0.0.1:8080")
        );
        assert_eq!(
            Source::from_env(env("http://localhost:9")),
            Source::local("http://localhost:9")
        );
        for refused in [
            "http://evil.com",
            "https://evil.com",
            "http://127.0.0.1.evil.com:80",
            "ftp://127.0.0.1:1",
            "",
            "http://127.0.0.1",
        ] {
            assert_eq!(
                Source::from_env(env(refused)),
                Source::github(),
                "{refused:?}"
            );
        }
        let local = Source::local("http://127.0.0.1:8080");
        assert_eq!(local.api_latest(), "http://127.0.0.1:8080/latest");
        assert!(local.trusts("http://127.0.0.1:8080/download/x"));
        assert!(
            !local.trusts("https://github.com/angeldelcorral/myTerm/releases/download/v0.2.0/x")
        );
    }

    // ---- deciding whether to announce ----

    #[test]
    fn a_newer_release_is_announced_with_this_platforms_installer() {
        let fake = server();
        let mut state = State::default();
        let out = check(
            &fake,
            &Source::github(),
            &mut state,
            &request("0.1.0", 1000, false),
        )
        .unwrap();
        let Outcome::Available(found) = out else {
            panic!("{out:?}")
        };
        assert_eq!(found.release.version, v("0.2.0"));
        let (installer, checksum) = found.installer.expect("linux x86_64 installer");
        assert_eq!(installer.name, "myterm-installer-linux-x86_64");
        assert_eq!(checksum.name, "myterm-installer-linux-x86_64.sha256");
        assert_eq!(state.last_check, 1000);
    }

    #[test]
    fn the_same_or_an_older_release_is_not_announced() {
        for current in ["0.2.0", "0.3.0", "1.0.0"] {
            let mut state = State::default();
            let out = check(
                &server(),
                &Source::github(),
                &mut state,
                &request(current, 5, false),
            )
            .unwrap();
            assert_eq!(out, Outcome::UpToDate, "{current}");
            assert_eq!(state.last_check, 5, "a successful check is remembered");
        }
    }

    #[test]
    fn a_check_within_a_day_makes_no_request_unless_forced() {
        let fake = server();
        let mut state = State {
            last_check: 1000,
            skipped: None,
        };
        let soon = 1000 + CHECK_INTERVAL_SECS - 1;
        assert_eq!(
            check(
                &fake,
                &Source::github(),
                &mut state,
                &request("0.1.0", soon, false)
            )
            .unwrap(),
            Outcome::Throttled
        );
        assert!(fake.calls.borrow().is_empty(), "throttled means no network");
        assert_eq!(state.last_check, 1000);
        let due = 1000 + CHECK_INTERVAL_SECS;
        assert!(matches!(
            check(
                &fake,
                &Source::github(),
                &mut state,
                &request("0.1.0", due, false)
            )
            .unwrap(),
            Outcome::Available(_)
        ));
        let mut again = State {
            last_check: due,
            skipped: None,
        };
        assert!(
            matches!(
                check(
                    &fake,
                    &Source::github(),
                    &mut again,
                    &request("0.1.0", due + 1, true)
                )
                .unwrap(),
                Outcome::Available(_)
            ),
            "force ignores the throttle"
        );
    }

    #[test]
    fn a_clock_that_went_backwards_does_not_block_checks_forever() {
        let mut state = State {
            last_check: u64::MAX,
            skipped: None,
        };
        let out = check(
            &server(),
            &Source::github(),
            &mut state,
            &request("0.1.0", 10, false),
        )
        .unwrap();
        assert!(matches!(out, Outcome::Available(_)), "{out:?}");
    }

    #[test]
    fn a_skipped_version_is_not_announced_but_a_later_one_is_and_force_ignores_the_skip() {
        let mut state = State {
            last_check: 0,
            skipped: Some(v("0.2.0")),
        };
        assert_eq!(
            check(
                &server(),
                &Source::github(),
                &mut state,
                &request("0.1.0", 1, false)
            )
            .unwrap(),
            Outcome::Skipped(v("0.2.0"))
        );
        let mut state = State {
            last_check: 0,
            skipped: Some(v("0.1.5")),
        };
        assert!(matches!(
            check(
                &server(),
                &Source::github(),
                &mut state,
                &request("0.1.0", 1, false)
            )
            .unwrap(),
            Outcome::Available(_)
        ));
        let mut state = State {
            last_check: 0,
            skipped: Some(v("0.2.0")),
        };
        assert!(matches!(
            check(
                &server(),
                &Source::github(),
                &mut state,
                &request("0.1.0", 1, true)
            )
            .unwrap(),
            Outcome::Available(_)
        ));
    }

    #[test]
    fn a_platform_without_an_installer_still_hears_about_the_release() {
        let mut state = State::default();
        let req = Request {
            current: v("0.1.0"),
            os: "linux",
            arch: "aarch64",
            now: 1,
            force: false,
        };
        let Outcome::Available(found) =
            check(&server(), &Source::github(), &mut state, &req).unwrap()
        else {
            panic!()
        };
        assert!(found.installer.is_none());
    }

    #[test]
    fn a_release_missing_the_checksum_file_has_no_usable_installer() {
        let json = release_json().replace("myterm-installer-linux-x86_64.sha256", "other.txt");
        let fake = Fake::default().with(API, json.as_bytes());
        let mut state = State::default();
        let Outcome::Available(found) = check(
            &fake,
            &Source::github(),
            &mut state,
            &request("0.1.0", 1, false),
        )
        .unwrap() else {
            panic!()
        };
        assert!(
            found.installer.is_none(),
            "never download without a checksum to verify against"
        );
    }

    #[test]
    fn a_failed_request_is_an_error_and_is_not_remembered_as_a_check() {
        let fake = Fake::default().failing(API, UpdateError::Network("offline".into()));
        let mut state = State {
            last_check: 3,
            skipped: None,
        };
        let err = check(
            &fake,
            &Source::github(),
            &mut state,
            &request("0.1.0", 99999999, false),
        )
        .unwrap_err();
        assert_eq!(err, UpdateError::Network("offline".into()));
        assert_eq!(state.last_check, 3);
        let junk = Fake::default().with(API, b"<html>rate limited</html>");
        assert!(matches!(
            check(
                &junk,
                &Source::github(),
                &mut state,
                &request("0.1.0", 99999999, false)
            ),
            Err(UpdateError::BadResponse(_))
        ));
        assert_eq!(state.last_check, 3);
    }

    // ---- remembering ----

    #[test]
    fn state_survives_a_restart() {
        let dir = scratch();
        let path = dir.join("nested/update-state.json");
        let state = State {
            last_check: 1234,
            skipped: Some(v("0.2.0")),
        };
        state.save(&path).unwrap();
        assert_eq!(State::load(&path), state);
        State {
            last_check: 5,
            skipped: None,
        }
        .save(&path)
        .unwrap();
        assert_eq!(
            State::load(&path),
            State {
                last_check: 5,
                skipped: None
            }
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_or_damaged_state_is_just_the_default() {
        let dir = scratch();
        assert_eq!(State::load(&dir.join("absent.json")), State::default());
        for junk in [
            "",
            "not json",
            "[]",
            r#"{"last_check":"x"}"#,
            r#"{"last_check":-1}"#,
        ] {
            std::fs::write(dir.join("s.json"), junk).unwrap();
            assert_eq!(
                State::load(&dir.join("s.json")),
                State::default(),
                "{junk:?}"
            );
        }
        std::fs::write(
            dir.join("s.json"),
            r#"{"last_check":9,"skipped":"garbage"}"#,
        )
        .unwrap();
        assert_eq!(
            State::load(&dir.join("s.json")),
            State {
                last_check: 9,
                skipped: None
            }
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
