//! Update logic that needs no network: versions, which installer belongs to
//! this machine, release notes as plain text, and the update screen.
//!
//! Like the shell picker, the screen is a state machine plus a [`Grid`], so it
//! is drawn by the normal text pipeline and tested without a window.

use std::cell::Cell;
use std::fmt;

use crate::cell::Attrs;
use crate::grid::Grid;
use crate::overlay::{dim_attrs, title_attrs, write_line, write_wrapped, ACCENT};

/// A `major.minor.patch` version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    /// Parse `1.2.3` or `v1.2.3`. Anything else, including pre-release
    /// suffixes such as `1.2.3-rc1`, is rejected.
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut next = || {
            let part = parts.next()?;
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            part.parse::<u64>().ok()
        };
        let version = Version {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Whether `latest` is a newer release than `current`.
pub fn is_newer(current: Version, latest: Version) -> bool {
    latest > current
}

/// Name of the release asset that installs myTerm on this platform, given
/// Rust's `std::env::consts::OS` and `ARCH`. `None` when none is published.
pub fn installer_asset(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some("myterm-installer-linux-x86_64"),
        ("macos", "aarch64") => Some("myterm-installer-macos-arm64"),
        ("macos", "x86_64") => Some("myterm-installer-macos-x86_64"),
        ("windows", "x86_64") => Some("myterm-installer-windows-x86_64.exe"),
        _ => None,
    }
}

/// Release notes (Markdown) as plain lines for the update screen.
pub fn plain_notes(markdown: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut title_dropped = false;
    for raw in markdown.lines() {
        let line = raw.trim();
        // The screen has its own title, so a heading that opens the notes is
        // dropped; the ones after it name groups of changes and stay.
        if line.starts_with('#') && lines.is_empty() && !title_dropped {
            title_dropped = true;
            continue;
        }
        let line = line.trim_start_matches('#').trim_start();
        let line = match line.strip_prefix("* ").or_else(|| line.strip_prefix("- ")) {
            Some(item) => format!("\u{2022} {}", plain_inline(item)),
            None => plain_inline(line),
        };
        // One blank line at most between paragraphs, none at the top.
        if line.is_empty() && lines.last().is_none_or(|last| last.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(|last| last.is_empty()) {
        lines.pop();
    }
    lines
}

/// Drop emphasis and code markers and turn `[text](url)` into `text`.
fn plain_inline(text: &str) -> String {
    let text = text.replace("**", "").replace('`', "");
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        let link = after.find("](").and_then(|close| {
            let url = &after[close + 2..];
            url.find(')').map(|end| (close, close + 2 + end + 1))
        });
        match link {
            Some((close, consumed)) => {
                out.push_str(&rest[..open]);
                out.push_str(&after[..close]);
                rest = &after[consumed..];
            }
            None => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// What the update screen announces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub version: Version,
    pub current: Version,
    pub notes: Vec<String>,
    /// Panes open right now; the update closes them all.
    pub open_panes: usize,
    /// False when this copy of myTerm was not put there by the installer, so
    /// it cannot be updated in place.
    pub installable: bool,
    /// Where to download by hand.
    pub page: String,
}

/// A key the update screen reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateKey {
    Enter,
    Escape,
    Up,
    Down,
    /// `S`
    Skip,
    /// `L`
    Later,
}

/// What the application must do after a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateAction {
    None,
    /// Close the screen.
    Close,
    /// Remember that this version is skipped, then close the screen.
    Skip(Version),
    /// Start the update: download, hand over to the installer, close myTerm.
    Install,
}

/// The step the update screen is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateScreen {
    Offer,
    Confirm,
    Downloading,
    Failed(String),
    UpToDate(Version),
}

/// The update screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePrompt {
    offer: Option<Offer>,
    screen: UpdateScreen,
    scroll: usize,
    /// How far the notes can scroll, as measured by the last [`render`].
    ///
    /// [`render`]: UpdatePrompt::render
    max_scroll: Cell<usize>,
}

impl UpdatePrompt {
    /// Announce a newer version.
    pub fn offer(offer: Offer) -> Self {
        Self {
            offer: Some(offer),
            screen: UpdateScreen::Offer,
            scroll: 0,
            max_scroll: Cell::new(usize::MAX),
        }
    }

    /// Tell the user myTerm is already the latest version.
    pub fn up_to_date(current: Version) -> Self {
        Self {
            offer: None,
            screen: UpdateScreen::UpToDate(current),
            scroll: 0,
            max_scroll: Cell::new(0),
        }
    }

    /// The step the screen is on.
    pub fn screen(&self) -> &UpdateScreen {
        &self.screen
    }

    /// Show that the download or the hand-over failed; Enter tries again.
    pub fn failed(&mut self, message: String) {
        self.screen = UpdateScreen::Failed(message);
    }

    /// React to a key.
    pub fn press(&mut self, key: UpdateKey) -> UpdateAction {
        match (&self.screen, key) {
            (UpdateScreen::Offer, UpdateKey::Up) => {
                self.scroll = self.scroll.saturating_sub(1);
                UpdateAction::None
            }
            (UpdateScreen::Offer, UpdateKey::Down) => {
                self.scroll = (self.scroll + 1).min(self.max_scroll.get());
                UpdateAction::None
            }
            (UpdateScreen::Offer, UpdateKey::Enter) => {
                if self.offer.as_ref().is_some_and(|offer| offer.installable) {
                    self.screen = UpdateScreen::Confirm;
                    UpdateAction::None
                } else {
                    UpdateAction::Close
                }
            }
            (UpdateScreen::Offer, UpdateKey::Skip) => match &self.offer {
                Some(offer) => UpdateAction::Skip(offer.version),
                None => UpdateAction::Close,
            },
            (UpdateScreen::Offer, UpdateKey::Later | UpdateKey::Escape) => UpdateAction::Close,
            (UpdateScreen::Confirm, UpdateKey::Enter) => {
                self.screen = UpdateScreen::Downloading;
                UpdateAction::Install
            }
            (UpdateScreen::Confirm, UpdateKey::Escape) => {
                self.screen = UpdateScreen::Offer;
                UpdateAction::None
            }
            (UpdateScreen::Failed(_), UpdateKey::Enter) => {
                self.screen = UpdateScreen::Confirm;
                UpdateAction::None
            }
            (UpdateScreen::Failed(_), UpdateKey::Escape) => UpdateAction::Close,
            (UpdateScreen::UpToDate(_), _) => UpdateAction::Close,
            _ => UpdateAction::None,
        }
    }

    /// Draw the screen into a fresh `cols` x `rows` grid.
    pub fn render(&self, cols: usize, rows: usize) -> Grid {
        let (cols, rows) = (cols.max(1), rows.max(1));
        let mut grid = Grid::new(cols, rows, 0);
        let (title, dim, plain) = (title_attrs(), dim_attrs(), Attrs::default());
        let version = self.offer.as_ref().map(|offer| offer.version.to_string());
        let version = version.unwrap_or_default();
        let footer = |grid: &mut Grid, text: &str| write_line(grid, rows - 1, text, dim);

        match &self.screen {
            UpdateScreen::Offer => self.render_offer(&mut grid),
            UpdateScreen::Confirm => {
                write_line(&mut grid, 0, "Close myTerm to update?", title);
                let mut row = 2;
                row = write_wrapped(
                    &mut grid,
                    row,
                    &format!("myTerm will close now and start again on version {version} when the update is done."),
                    plain,
                );
                let panes = self.offer.as_ref().map_or(0, |offer| offer.open_panes);
                if panes > 0 {
                    let noun = if panes == 1 { "pane" } else { "panes" };
                    write_wrapped(
                        &mut grid,
                        row + 1,
                        &format!("Your {panes} open {noun} will be closed, and so will any program running in {}.", if panes == 1 { "it" } else { "them" }),
                        plain,
                    );
                }
                footer(&mut grid, "Y/Enter  Close and update    N/Esc  Back");
            }
            UpdateScreen::Downloading => {
                write_line(
                    &mut grid,
                    0,
                    &format!("Downloading myTerm {version}..."),
                    title,
                );
                write_wrapped(
                    &mut grid,
                    2,
                    "Please wait. Nothing has been changed yet.",
                    plain,
                );
            }
            UpdateScreen::Failed(message) => {
                write_line(&mut grid, 0, "Update failed", title);
                let next = write_wrapped(&mut grid, 2, message, plain);
                write_wrapped(&mut grid, next + 1, "Nothing was changed.", plain);
                footer(&mut grid, "Y/Enter  Try again    N/Esc  Close");
            }
            UpdateScreen::UpToDate(current) => {
                write_line(&mut grid, 0, "myTerm is up to date", title);
                write_line(
                    &mut grid,
                    2,
                    &format!("You have {current}, the latest version."),
                    plain,
                );
                footer(&mut grid, "Press any key");
            }
        }
        grid
    }

    fn render_offer(&self, grid: &mut Grid) {
        let Some(offer) = &self.offer else {
            return;
        };
        let (cols, rows) = (grid.cols(), grid.rows());
        let (title, dim, plain) = (title_attrs(), dim_attrs(), Attrs::default());
        write_line(
            grid,
            0,
            &format!("myTerm {} is available", offer.version),
            title,
        );
        write_line(grid, 1, &format!("You have {}.", offer.current), dim);

        let mut row = 3;
        if !offer.installable {
            row = write_wrapped(
                grid,
                row,
                "This copy of myTerm was not installed with the myTerm installer, so it cannot update itself.",
                plain,
            );
            row = write_wrapped(grid, row, "Download the new version from:", plain);
            row = write_wrapped(
                grid,
                row,
                &offer.page,
                Attrs {
                    fg: ACCENT,
                    ..Attrs::default()
                },
            );
            row += 1;
        }
        write_line(grid, row, "What's new", title);
        row += 1;

        // Wrap the notes first so scrolling counts what is on screen.
        let width = cols.max(1);
        let lines: Vec<String> = offer
            .notes
            .iter()
            .flat_map(|note| {
                let chars: Vec<char> = note.chars().collect();
                if chars.is_empty() {
                    vec![String::new()]
                } else {
                    chars
                        .chunks(width)
                        .map(|chunk| chunk.iter().collect())
                        .collect()
                }
            })
            .collect();
        let visible = rows.saturating_sub(2).saturating_sub(row);
        let max_scroll = lines.len().saturating_sub(visible);
        self.max_scroll.set(max_scroll);
        let first = self.scroll.min(max_scroll);
        for (offset, line) in lines.iter().skip(first).take(visible).enumerate() {
            write_line(grid, row + offset, line, plain);
        }
        if max_scroll > 0 && rows >= 2 {
            write_line(grid, rows - 2, "Up/Down  scroll the notes", dim);
        }
        let keys = if offer.installable {
            "Update now?  Y/Enter Yes   N/Esc No   S  Skip this version"
        } else {
            "S  Skip this version    N/Esc  Close"
        };
        write_line(grid, rows - 1, keys, dim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).expect("valid version")
    }

    #[test]
    fn versions_parse_with_or_without_a_leading_v() {
        assert_eq!(
            v("1.2.3"),
            Version {
                major: 1,
                minor: 2,
                patch: 3
            }
        );
        assert_eq!(
            v("v0.10.7"),
            Version {
                major: 0,
                minor: 10,
                patch: 7
            }
        );
        assert_eq!(v("v1.2.3").to_string(), "1.2.3");
    }

    #[test]
    fn anything_that_is_not_three_plain_numbers_is_rejected() {
        for bad in [
            "",
            "v",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "1.2.3-rc1",
            "1.2.3+build",
            " 1.2.3",
            "V1.2.3",
            "-1.2.3",
            "1..3",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn newer_means_strictly_greater_and_compares_numbers_not_text() {
        assert!(is_newer(v("0.9.0"), v("0.10.0")), "10 is more than 9");
        assert!(is_newer(v("1.9.9"), v("2.0.0")));
        assert!(is_newer(v("1.2.3"), v("1.2.4")));
        assert!(
            !is_newer(v("1.2.3"), v("1.2.3")),
            "the same version is not an update"
        );
        assert!(!is_newer(v("1.3.0"), v("1.2.9")), "never offer a downgrade");
    }

    #[test]
    fn each_published_platform_has_its_installer_and_the_rest_have_none() {
        assert_eq!(
            installer_asset("linux", "x86_64"),
            Some("myterm-installer-linux-x86_64")
        );
        assert_eq!(
            installer_asset("macos", "aarch64"),
            Some("myterm-installer-macos-arm64")
        );
        assert_eq!(
            installer_asset("macos", "x86_64"),
            Some("myterm-installer-macos-x86_64")
        );
        assert_eq!(
            installer_asset("windows", "x86_64"),
            Some("myterm-installer-windows-x86_64.exe")
        );
        assert_eq!(installer_asset("linux", "aarch64"), None);
        assert_eq!(installer_asset("freebsd", "x86_64"), None);
        assert_eq!(installer_asset("windows", "aarch64"), None);
    }

    #[test]
    fn a_heading_before_any_content_is_dropped_but_later_headings_stay() {
        // The update screen has its own "What's new" title; GitHub's generated
        // notes open with a heading of their own.
        assert_eq!(
            plain_notes("## What's Changed\n\n### Fixes\n* one\n### Features\n* two"),
            vec![
                "Fixes".to_string(),
                "\u{2022} one".to_string(),
                "Features".to_string(),
                "\u{2022} two".to_string(),
            ]
        );
        assert!(plain_notes("# Title only").is_empty());
        assert_eq!(
            plain_notes("text\n## Later"),
            vec!["text".to_string(), "Later".to_string()]
        );
    }

    #[test]
    fn markdown_notes_become_plain_lines() {
        let md = "## What's Changed\r\n* feat: **tabs** and `splits` by @someone in https://x/pull/1\n- fix: see [the docs](https://example.com/docs)\n\n\n\n**Full Changelog**: https://x/compare/v1...v2\n";
        assert_eq!(
            plain_notes(md),
            vec![
                "\u{2022} feat: tabs and splits by @someone in https://x/pull/1".to_string(),
                "\u{2022} fix: see the docs".to_string(),
                String::new(),
                "Full Changelog: https://x/compare/v1...v2".to_string(),
            ]
        );
    }

    #[test]
    fn empty_notes_are_an_empty_list_and_edges_are_trimmed() {
        assert!(plain_notes("").is_empty());
        assert!(plain_notes("\n\n  \n").is_empty());
        assert_eq!(plain_notes("\n\nhello\n\n"), vec!["hello".to_string()]);
    }

    fn offer() -> Offer {
        Offer {
            version: v("0.2.0"),
            current: v("0.1.0"),
            notes: vec![
                "Tabs and splits".into(),
                "\u{2022} faster".into(),
                "\u{2022} fewer bugs".into(),
            ],
            open_panes: 3,
            installable: true,
            page: "https://github.com/angeldelcorral/myTerm/releases/tag/v0.2.0".into(),
        }
    }

    fn text(grid: &Grid) -> String {
        grid.screen()
            .iter()
            .map(|row| {
                row.iter()
                    .map(|c| c.ch)
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn enter_asks_for_confirmation_and_a_second_enter_starts_the_update() {
        let mut p = UpdatePrompt::offer(offer());
        assert_eq!(p.screen(), &UpdateScreen::Offer);
        assert_eq!(p.press(UpdateKey::Enter), UpdateAction::None);
        assert_eq!(p.screen(), &UpdateScreen::Confirm);
        assert_eq!(p.press(UpdateKey::Enter), UpdateAction::Install);
        assert_eq!(p.screen(), &UpdateScreen::Downloading);
    }

    #[test]
    fn escape_in_the_confirmation_goes_back_without_updating() {
        let mut p = UpdatePrompt::offer(offer());
        p.press(UpdateKey::Enter);
        assert_eq!(p.press(UpdateKey::Escape), UpdateAction::None);
        assert_eq!(p.screen(), &UpdateScreen::Offer);
    }

    #[test]
    fn skip_names_the_version_and_later_or_escape_just_close() {
        let mut p = UpdatePrompt::offer(offer());
        assert_eq!(p.press(UpdateKey::Skip), UpdateAction::Skip(v("0.2.0")));
        let mut p = UpdatePrompt::offer(offer());
        assert_eq!(p.press(UpdateKey::Later), UpdateAction::Close);
        let mut p = UpdatePrompt::offer(offer());
        assert_eq!(p.press(UpdateKey::Escape), UpdateAction::Close);
    }

    #[test]
    fn skip_and_later_do_nothing_once_the_confirmation_or_download_is_showing() {
        let mut p = UpdatePrompt::offer(offer());
        p.press(UpdateKey::Enter);
        assert_eq!(p.press(UpdateKey::Skip), UpdateAction::None);
        assert_eq!(p.press(UpdateKey::Later), UpdateAction::None);
        p.press(UpdateKey::Enter);
        assert_eq!(p.press(UpdateKey::Skip), UpdateAction::None);
        assert_eq!(
            p.press(UpdateKey::Enter),
            UpdateAction::None,
            "no second download"
        );
        assert_eq!(p.screen(), &UpdateScreen::Downloading);
    }

    #[test]
    fn a_copy_the_installer_did_not_put_there_cannot_be_updated_in_place() {
        let mut o = offer();
        o.installable = false;
        let mut p = UpdatePrompt::offer(o);
        assert_eq!(
            p.press(UpdateKey::Enter),
            UpdateAction::Close,
            "Enter only dismisses"
        );
        assert_eq!(p.screen(), &UpdateScreen::Offer);
        let mut o = offer();
        o.installable = false;
        assert_eq!(
            UpdatePrompt::offer(o).press(UpdateKey::Skip),
            UpdateAction::Skip(v("0.2.0"))
        );
    }

    #[test]
    fn a_failed_update_shows_why_and_enter_goes_back_to_the_confirmation() {
        let mut p = UpdatePrompt::offer(offer());
        p.press(UpdateKey::Enter);
        p.press(UpdateKey::Enter);
        p.failed("checksum mismatch".into());
        assert_eq!(
            p.screen(),
            &UpdateScreen::Failed("checksum mismatch".into())
        );
        assert_eq!(p.press(UpdateKey::Enter), UpdateAction::None);
        assert_eq!(p.screen(), &UpdateScreen::Confirm);
        p.press(UpdateKey::Enter);
        p.failed("again".into());
        assert_eq!(p.press(UpdateKey::Escape), UpdateAction::Close);
    }

    #[test]
    fn the_up_to_date_screen_closes_on_any_key() {
        for key in [
            UpdateKey::Enter,
            UpdateKey::Escape,
            UpdateKey::Skip,
            UpdateKey::Later,
            UpdateKey::Up,
        ] {
            let mut p = UpdatePrompt::up_to_date(v("0.1.0"));
            assert_eq!(p.press(key), UpdateAction::Close, "{key:?}");
        }
    }

    #[test]
    fn the_offer_screen_shows_both_versions_the_notes_and_the_keys() {
        let t = text(&UpdatePrompt::offer(offer()).render(80, 20));
        assert!(t.contains("myTerm 0.2.0 is available"), "{t}");
        assert!(t.contains("You have 0.1.0"), "{t}");
        assert!(
            t.contains("Tabs and splits") && t.contains("fewer bugs"),
            "{t}"
        );
        assert!(
            t.contains("Update now?") && t.contains("Y/Enter") && t.contains("N/Esc"),
            "{t}"
        );
        assert!(t.contains("S") && t.contains("Skip this version"), "{t}");
    }

    #[test]
    fn the_offer_for_a_foreign_copy_points_to_the_download_page_instead_of_updating() {
        let mut o = offer();
        o.installable = false;
        let t = text(&UpdatePrompt::offer(o).render(100, 20));
        assert!(t.contains("not installed with the myTerm installer"), "{t}");
        assert!(
            t.contains("https://github.com/angeldelcorral/myTerm/releases/tag/v0.2.0"),
            "{t}"
        );
        assert!(!t.contains("Update now"), "{t}");
        assert!(t.contains("Skip this version"), "{t}");
    }

    #[test]
    fn long_notes_scroll_and_never_hide_the_keys() {
        let mut o = offer();
        o.notes = (1..=40).map(|i| format!("note {i}")).collect();
        let mut p = UpdatePrompt::offer(o);
        let first = text(&p.render(60, 14));
        assert!(
            first.contains("note 1\n") || first.contains("note 1 "),
            "{first}"
        );
        assert!(!first.contains("note 40"), "{first}");
        assert!(
            first.contains("Skip this version"),
            "the keys stay visible: {first}"
        );
        for _ in 0..200 {
            p.press(UpdateKey::Down);
        }
        let last = text(&p.render(60, 14));
        assert!(last.contains("note 40"), "{last}");
        assert!(last.contains("Skip this version"), "{last}");
        for _ in 0..500 {
            p.press(UpdateKey::Up);
        }
        assert!(
            text(&p.render(60, 14)).contains("note 1\n"),
            "scrolls back to the top"
        );
    }

    #[test]
    fn the_confirmation_says_myterm_will_close_and_how_many_panes_it_takes_with_it() {
        let mut p = UpdatePrompt::offer(offer());
        p.press(UpdateKey::Enter);
        let t = text(&p.render(80, 20));
        assert!(t.contains("Close myTerm to update?"), "{t}");
        assert!(t.contains("3 open panes"), "{t}");
        assert!(t.contains("Close and update") && t.contains("Esc"), "{t}");
        let mut o = offer();
        o.open_panes = 1;
        let mut p = UpdatePrompt::offer(o);
        p.press(UpdateKey::Enter);
        assert!(text(&p.render(80, 20)).contains("1 open pane"), "singular");
    }

    #[test]
    fn the_other_screens_say_what_is_happening() {
        let mut p = UpdatePrompt::offer(offer());
        p.press(UpdateKey::Enter);
        p.press(UpdateKey::Enter);
        let t = text(&p.render(80, 20));
        assert!(t.contains("Downloading myTerm 0.2.0"), "{t}");
        assert!(t.contains("Nothing has been changed yet"), "{t}");
        p.failed("could not reach github.com".into());
        let t = text(&p.render(80, 20));
        assert!(
            t.contains("Update failed") && t.contains("could not reach github.com"),
            "{t}"
        );
        assert!(
            t.contains("Nothing was changed") && t.contains("Try again"),
            "{t}"
        );
        let t = text(&UpdatePrompt::up_to_date(v("0.1.0")).render(80, 20));
        assert!(
            t.contains("myTerm is up to date") && t.contains("0.1.0"),
            "{t}"
        );
    }

    #[test]
    fn every_screen_fits_a_tiny_window_without_panicking() {
        let mut p = UpdatePrompt::offer(offer());
        let _ = p.render(1, 1);
        let _ = p.render(10, 3);
        p.press(UpdateKey::Enter);
        let _ = p.render(10, 3);
        p.press(UpdateKey::Enter);
        let _ = p.render(10, 3);
        p.failed("x".repeat(500));
        let _ = p.render(10, 3);
        let _ = UpdatePrompt::up_to_date(v("1.0.0")).render(0, 0);
    }
}
