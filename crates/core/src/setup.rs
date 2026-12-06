//! Guided installation of prompt frameworks (oh-my-zsh, oh-my-posh).
//!
//! This module only *describes* an install: which tool, whether it can run on
//! this machine, and the exact command. The application then types that
//! command into the user's own terminal so it runs in plain sight. Nothing is
//! downloaded or executed from here, and no shell startup file is edited.
//!
//! Commands come from the projects' official documentation:
//! - oh-my-zsh: <https://github.com/ohmyzsh/ohmyzsh#unattended-install>
//! - oh-my-posh: <https://ohmyposh.dev/docs/installation>

use std::path::{Path, PathBuf};

use crate::config::{command_in_dirs, path_dirs};
use crate::grid::Grid;
use crate::overlay::{dim_attrs, title_attrs, write_line, write_wrapped, ACCENT};

/// A tool the setup menu can install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    OhMyZsh,
    OhMyPosh,
}

/// Operating system family an install plan targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetOs {
    Linux,
    MacOs,
    Windows,
}

impl TargetOs {
    /// The OS this binary was compiled for.
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

/// What is already present on the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Probe {
    pub zsh_available: bool,
    pub brew_available: bool,
    pub ohmyzsh_installed: bool,
    pub ohmyposh_installed: bool,
}

impl Probe {
    /// Inspect `PATH` and the home directory.
    pub fn detect() -> Self {
        let dirs = path_dirs();
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        let zsh_dir = std::env::var_os("ZSH").map(PathBuf::from);
        Self {
            zsh_available: command_in_dirs("zsh", &dirs),
            brew_available: command_in_dirs("brew", &dirs),
            ohmyzsh_installed: oh_my_zsh_dir_exists(zsh_dir.as_deref(), home.as_deref()),
            ohmyposh_installed: command_in_dirs("oh-my-posh", &dirs),
        }
    }
}

fn oh_my_zsh_dir_exists(zsh_env: Option<&Path>, home: Option<&Path>) -> bool {
    zsh_env.is_some_and(Path::is_dir) || home.is_some_and(|home| home.join(".oh-my-zsh").is_dir())
}

/// Whether a tool can be installed right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Installed,
    Available,
    /// Cannot be installed here; the text says why and what to do.
    Blocked(String),
}

/// Everything shown on the confirmation screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub summary: &'static str,
    /// Page the command comes from, so the user can read it.
    pub source: &'static str,
    /// Exact text typed into the terminal.
    pub command: String,
    /// Manual step that remains after the install.
    pub after: &'static str,
}

/// One row of the setup menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub tool: Tool,
    pub name: &'static str,
    pub status: Status,
    /// Present only when `status` is [`Status::Available`].
    pub plan: Option<Plan>,
}

const OH_MY_ZSH_COMMAND: &str = "KEEP_ZSHRC=yes sh -c \"$(curl -fsSL \
https://raw.githubusercontent.com/ohmyzsh/ohmyzsh/master/tools/install.sh)\" \"\" --unattended";

/// The menu rows for `os` given what `probe` found.
pub fn items(os: TargetOs, probe: Probe) -> Vec<Item> {
    vec![oh_my_zsh(os, probe), oh_my_posh(os, probe)]
}

fn oh_my_zsh(os: TargetOs, probe: Probe) -> Item {
    let name = "oh-my-zsh";
    let status = if os == TargetOs::Windows {
        Status::Blocked(
            "oh-my-zsh is zsh-only and runs on Windows only under WSL/MSYS2; \
             use oh-my-posh natively"
                .to_string(),
        )
    } else if probe.ohmyzsh_installed {
        Status::Installed
    } else if !probe.zsh_available {
        Status::Blocked("zsh was not found on PATH; install zsh first".to_string())
    } else {
        Status::Available
    };
    let plan = (status == Status::Available).then(|| Plan {
        summary: "Zsh framework with themes and plugins. --unattended keeps your \
                  current shell and an existing ~/.zshrc untouched.",
        source: "https://github.com/ohmyzsh/ohmyzsh#unattended-install",
        command: OH_MY_ZSH_COMMAND.to_string(),
        after: "Pick zsh with Ctrl+Shift+S, then set zsh_theme under [shell_integration].",
    });
    Item {
        tool: Tool::OhMyZsh,
        name,
        status,
        plan,
    }
}

fn oh_my_posh(os: TargetOs, probe: Probe) -> Item {
    let name = "oh-my-posh";
    let (status, command, source, after) = match os {
        TargetOs::Linux => (
            Status::Available,
            "curl -s https://ohmyposh.dev/install.sh | bash -s",
            "https://ohmyposh.dev/docs/installation/linux",
            "Add eval \"$(oh-my-posh init zsh)\" as the last line of ~/.zshrc \
             (use bash for ~/.bashrc), then restart the shell.",
        ),
        TargetOs::MacOs => (
            if probe.brew_available {
                Status::Available
            } else {
                Status::Blocked("Homebrew was not found on PATH; see https://brew.sh".to_string())
            },
            "brew install jandedobbeleer/oh-my-posh/oh-my-posh",
            "https://ohmyposh.dev/docs/installation/macos",
            "Add eval \"$(oh-my-posh init zsh)\" as the last line of ~/.zshrc, \
             then restart the shell.",
        ),
        TargetOs::Windows => (
            Status::Available,
            "winget install JanDeDobbeleer.OhMyPosh --source winget",
            "https://ohmyposh.dev/docs/installation/windows",
            "Enable it in your shell profile: https://ohmyposh.dev/docs/installation/prompt",
        ),
    };
    let status = if probe.ohmyposh_installed {
        Status::Installed
    } else {
        status
    };
    let plan = (status == Status::Available).then(|| Plan {
        summary: "Cross-platform prompt theme engine. Needs a Nerd Font, which myTerm \
                  uses by default.",
        source,
        command: command.to_string(),
        after,
    });
    Item {
        tool: Tool::OhMyPosh,
        name,
        status,
        plan,
    }
}

/// What the application should do after a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupAction {
    /// Nothing besides redrawing.
    None,
    /// Close the menu.
    Close,
    /// Close the menu and type this command, followed by Enter, into the terminal.
    Run(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    List,
    Confirm(usize),
}

/// State of the setup overlay: a list, then a confirmation screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupMenu {
    items: Vec<Item>,
    selected: usize,
    view: View,
}

impl SetupMenu {
    pub fn new(items: Vec<Item>) -> Self {
        Self {
            items,
            selected: 0,
            view: View::List,
        }
    }

    /// Menu for this machine.
    pub fn detect() -> Self {
        Self::new(items(TargetOs::current(), Probe::detect()))
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    /// True while the confirmation screen is showing.
    pub fn is_confirming(&self) -> bool {
        matches!(self.view, View::Confirm(_))
    }

    pub fn select_next(&mut self) {
        if self.view == View::List && !self.items.is_empty() {
            self.selected = (self.selected + 1) % self.items.len();
        }
    }

    pub fn select_previous(&mut self) {
        if self.view == View::List && !self.items.is_empty() {
            self.selected = (self.selected + self.items.len() - 1) % self.items.len();
        }
    }

    /// Enter: open the confirmation for an available tool, or confirm it.
    pub fn enter(&mut self) -> SetupAction {
        match self.view {
            View::List => {
                if self
                    .items
                    .get(self.selected)
                    .is_some_and(|item| item.plan.is_some())
                {
                    self.view = View::Confirm(self.selected);
                }
                SetupAction::None
            }
            View::Confirm(index) => match self.items.get(index).and_then(|i| i.plan.as_ref()) {
                Some(plan) => SetupAction::Run(plan.command.clone()),
                None => SetupAction::Close,
            },
        }
    }

    /// Escape: leave the confirmation screen, or close the menu.
    pub fn back(&mut self) -> SetupAction {
        match self.view {
            View::Confirm(_) => {
                self.view = View::List;
                SetupAction::None
            }
            View::List => SetupAction::Close,
        }
    }

    /// Draw the current screen into a fresh `cols` x `rows` grid.
    pub fn render(&self, cols: usize, rows: usize) -> Grid {
        let mut grid = Grid::new(cols, rows, 0);
        match self.view {
            View::List => self.render_list(&mut grid),
            View::Confirm(index) => self.render_confirm(&mut grid, index),
        }
        grid
    }

    fn render_list(&self, grid: &mut Grid) {
        write_line(grid, 0, "Install shell tools", title_attrs());
        write_line(
            grid,
            1,
            "Up/Down move  Enter select  Esc close",
            dim_attrs(),
        );
        for (index, item) in self.items.iter().enumerate() {
            let status = match &item.status {
                Status::Installed => "installed",
                Status::Available => "not installed",
                Status::Blocked(_) => "unavailable",
            };
            let text = format!(
                "{} {:<12} {status}",
                marker(index == self.selected),
                item.name
            );
            let attrs = if index == self.selected {
                title_attrs()
            } else {
                Default::default()
            };
            write_line(grid, index + 3, &text, attrs);
        }
        if let Some(item) = self.items.get(self.selected) {
            let detail = match &item.status {
                Status::Blocked(reason) => Some(reason.as_str()),
                Status::Installed => Some("Already installed."),
                Status::Available => None,
            };
            if let Some(detail) = detail {
                write_wrapped(grid, self.items.len() + 4, detail, dim_attrs());
            }
        }
    }

    fn render_confirm(&self, grid: &mut Grid, index: usize) {
        let Some((item, plan)) = self
            .items
            .get(index)
            .and_then(|item| item.plan.as_ref().map(|plan| (item, plan)))
        else {
            return;
        };
        write_line(grid, 0, &format!("Install {}", item.name), title_attrs());
        let mut row = write_wrapped(grid, 2, plan.summary, Default::default());
        row = write_wrapped(
            grid,
            row + 1,
            &format!("Source: {}", plan.source),
            dim_attrs(),
        );
        row = write_wrapped(
            grid,
            row + 1,
            "This exact command will be typed and run in this terminal:",
            Default::default(),
        );
        let command = crate::cell::Attrs {
            fg: ACCENT,
            ..Default::default()
        };
        row = write_wrapped(grid, row, &plan.command, command);
        row = write_wrapped(
            grid,
            row + 1,
            &format!("Afterwards: {}", plan.after),
            dim_attrs(),
        );
        write_line(grid, row + 1, "Enter run  Esc back", dim_attrs());
    }
}

fn marker(selected: bool) -> char {
    if selected {
        '>'
    } else {
        ' '
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_text(grid: &Grid, row: usize) -> String {
        grid.screen()[row]
            .iter()
            .map(|c| c.ch)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    fn screen(grid: &Grid) -> String {
        (0..grid.rows())
            .map(|row| row_text(grid, row))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn find(items: &[Item], tool: Tool) -> &Item {
        items.iter().find(|item| item.tool == tool).unwrap()
    }

    const ZSH_READY: Probe = Probe {
        zsh_available: true,
        brew_available: true,
        ohmyzsh_installed: false,
        ohmyposh_installed: false,
    };

    #[test]
    fn oh_my_zsh_command_matches_the_documented_unattended_install() {
        let items = items(TargetOs::Linux, ZSH_READY);
        let plan = find(&items, Tool::OhMyZsh).plan.as_ref().unwrap();
        assert!(plan
            .command
            .contains("https://raw.githubusercontent.com/ohmyzsh/ohmyzsh/master/tools/install.sh"));
        // CHSH defaults to yes upstream; only --unattended keeps the shell.
        assert!(plan.command.ends_with("--unattended"));
        assert!(plan.command.starts_with("KEEP_ZSHRC=yes "));
    }

    #[test]
    fn oh_my_zsh_is_blocked_without_zsh() {
        let probe = Probe {
            zsh_available: false,
            ..ZSH_READY
        };
        let items = items(TargetOs::Linux, probe);
        let item = find(&items, Tool::OhMyZsh);
        assert!(matches!(&item.status, Status::Blocked(r) if r.contains("zsh")));
        assert!(item.plan.is_none());
    }

    #[test]
    fn oh_my_zsh_is_blocked_on_windows_even_with_zsh() {
        let items = items(TargetOs::Windows, ZSH_READY);
        let item = find(&items, Tool::OhMyZsh);
        assert!(matches!(&item.status, Status::Blocked(r) if r.contains("WSL")));
    }

    #[test]
    fn installed_tools_offer_no_plan() {
        let probe = Probe {
            ohmyzsh_installed: true,
            ohmyposh_installed: true,
            ..ZSH_READY
        };
        let items = items(TargetOs::Linux, probe);
        for item in &items {
            assert_eq!(item.status, Status::Installed);
            assert!(item.plan.is_none());
        }
    }

    #[test]
    fn oh_my_posh_uses_the_documented_command_per_os() {
        let commands: Vec<String> = [TargetOs::Linux, TargetOs::MacOs, TargetOs::Windows]
            .into_iter()
            .map(|os| {
                let items = items(os, ZSH_READY);
                find(&items, Tool::OhMyPosh).plan.clone().unwrap().command
            })
            .collect();
        assert_eq!(
            commands[0],
            "curl -s https://ohmyposh.dev/install.sh | bash -s"
        );
        assert_eq!(
            commands[1],
            "brew install jandedobbeleer/oh-my-posh/oh-my-posh"
        );
        assert_eq!(
            commands[2],
            "winget install JanDeDobbeleer.OhMyPosh --source winget"
        );
    }

    #[test]
    fn oh_my_posh_on_macos_needs_homebrew() {
        let probe = Probe {
            brew_available: false,
            ..ZSH_READY
        };
        let items = items(TargetOs::MacOs, probe);
        let item = find(&items, Tool::OhMyPosh);
        assert!(matches!(&item.status, Status::Blocked(r) if r.contains("Homebrew")));
        assert!(item.plan.is_none());
    }

    #[test]
    fn enter_needs_a_confirmation_before_anything_runs() {
        let mut menu = SetupMenu::new(items(TargetOs::Linux, ZSH_READY));
        assert_eq!(menu.enter(), SetupAction::None);
        assert!(menu.is_confirming());
        match menu.enter() {
            SetupAction::Run(command) => assert!(command.contains("ohmyzsh")),
            other => panic!("expected Run, got {other:?}"),
        }
    }

    #[test]
    fn back_leaves_confirmation_then_closes() {
        let mut menu = SetupMenu::new(items(TargetOs::Linux, ZSH_READY));
        menu.enter();
        assert_eq!(menu.back(), SetupAction::None);
        assert!(!menu.is_confirming());
        assert_eq!(menu.back(), SetupAction::Close);
    }

    #[test]
    fn enter_on_blocked_or_installed_rows_does_nothing() {
        let probe = Probe {
            zsh_available: false,
            ohmyposh_installed: true,
            ..ZSH_READY
        };
        let mut menu = SetupMenu::new(items(TargetOs::Linux, probe));
        assert_eq!(menu.enter(), SetupAction::None);
        assert!(!menu.is_confirming());
        menu.select_next();
        assert_eq!(menu.enter(), SetupAction::None);
        assert!(!menu.is_confirming());
    }

    #[test]
    fn selection_wraps_and_is_frozen_while_confirming() {
        let mut menu = SetupMenu::new(items(TargetOs::Linux, ZSH_READY));
        menu.select_previous();
        assert_eq!(menu.selected_index(), 1);
        menu.select_next();
        assert_eq!(menu.selected_index(), 0);
        menu.enter();
        menu.select_next();
        assert_eq!(menu.selected_index(), 0);
    }

    #[test]
    fn list_shows_status_and_the_reason_for_a_blocked_row() {
        let probe = Probe {
            zsh_available: false,
            ..ZSH_READY
        };
        let menu = SetupMenu::new(items(TargetOs::Linux, probe));
        let text = screen(&menu.render(80, 12));
        assert!(text.contains("> oh-my-zsh"));
        assert!(text.contains("unavailable"));
        assert!(text.contains("not installed"));
        assert!(text.contains("zsh was not found on PATH"));
    }

    #[test]
    fn confirmation_shows_the_whole_command_even_when_it_wraps() {
        let mut menu = SetupMenu::new(items(TargetOs::Linux, ZSH_READY));
        menu.enter();
        let grid = menu.render(40, 30);
        let flat: String = screen(&grid).replace('\n', "");
        let command = &find(menu.items(), Tool::OhMyZsh)
            .plan
            .as_ref()
            .unwrap()
            .command;
        // Wrapping at 40 columns splits the command across rows without loss.
        assert!(flat.contains(command.as_str()));
        assert!(screen(&grid).contains("Enter run  Esc back"));
    }

    #[test]
    fn tiny_screens_do_not_panic() {
        let mut menu = SetupMenu::new(items(TargetOs::Linux, ZSH_READY));
        let _ = menu.render(5, 2);
        menu.enter();
        let _ = menu.render(5, 2);
    }

    #[test]
    fn oh_my_zsh_dir_is_detected_from_zsh_env_or_home() {
        let base = std::env::temp_dir().join(format!("myterm-omz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("home/.oh-my-zsh")).unwrap();
        std::fs::create_dir_all(base.join("custom-zsh")).unwrap();

        assert!(oh_my_zsh_dir_exists(None, Some(&base.join("home"))));
        assert!(oh_my_zsh_dir_exists(Some(&base.join("custom-zsh")), None));
        assert!(!oh_my_zsh_dir_exists(None, Some(&base.join("custom-zsh"))));
        assert!(!oh_my_zsh_dir_exists(None, None));

        std::fs::remove_dir_all(&base).unwrap();
    }
}
