//! Guided installation of shell environments (shell + prompt framework).
//!
//! The menu is operating-system aware: it first detects the OS and the user's
//! current shell, then offers only the environments that make sense there:
//!
//! | OS      | Environments offered                                          |
//! |---------|---------------------------------------------------------------|
//! | Linux   | bash + oh-my-bash, zsh + oh-my-zsh, oh-my-posh                |
//! | macOS   | zsh + oh-my-zsh, bash + oh-my-bash, oh-my-posh                |
//! | Windows | PowerShell + oh-my-posh (oh-my-zsh/oh-my-bash need WSL/MSYS2) |
//!
//! This module only *describes* an install: the steps, whether they can run
//! here, and the exact commands. The application then types them into the
//! user's own terminal so they run in plain sight. Nothing is downloaded or
//! executed from here, and no shell startup file is edited by myTerm itself.
//!
//! Commands come from the projects' official documentation:
//! - oh-my-zsh: <https://github.com/ohmyzsh/ohmyzsh#unattended-install>
//! - oh-my-bash: <https://github.com/ohmybash/oh-my-bash#unattended-install>
//! - oh-my-posh: <https://ohmyposh.dev/docs/installation>
//! - PowerShell: <https://learn.microsoft.com/powershell/scripting/install/install-powershell-on-windows>

use std::path::{Path, PathBuf};

use crate::config::{command_in_dirs, path_dirs};
use crate::grid::Grid;
use crate::overlay::{dim_attrs, title_attrs, write_line, write_wrapped, ACCENT};

/// A prompt framework the setup menu can install.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    OhMyBash,
    OhMyZsh,
    OhMyPosh,
}

/// Operating system family the menu targets.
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

    /// Human-readable name for the menu header.
    pub fn label(self) -> &'static str {
        match self {
            Self::Linux => "Linux",
            Self::MacOs => "macOS",
            Self::Windows => "Windows",
        }
    }
}

/// System package manager used to install missing prerequisites.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageManager {
    Pacman,
    Apt,
    Dnf,
    Zypper,
    Brew,
}

impl PackageManager {
    fn install_command(self, packages: &[&str]) -> String {
        let list = packages.join(" ");
        match self {
            Self::Pacman => format!("sudo pacman -S {list}"),
            Self::Apt => format!("sudo apt install {list}"),
            Self::Dnf => format!("sudo dnf install {list}"),
            Self::Zypper => format!("sudo zypper install {list}"),
            Self::Brew => format!("brew install {list}"),
        }
    }
}

/// What is already present on the machine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Probe {
    /// File name of the shell the user runs today (for example `bash`).
    pub current_shell: String,
    pub zsh_available: bool,
    pub bash_available: bool,
    pub pwsh_available: bool,
    pub git_available: bool,
    pub winget_available: bool,
    pub package_manager: Option<PackageManager>,
    pub ohmybash_installed: bool,
    pub ohmyzsh_installed: bool,
    pub ohmyposh_installed: bool,
}

impl Probe {
    /// Inspect `PATH` and the home directory. `current_shell` is the configured
    /// or inherited shell (a path or a bare name).
    pub fn detect(os: TargetOs, current_shell: &str) -> Self {
        let dirs = path_dirs();
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        let env_dir = |key: &str| std::env::var_os(key).map(PathBuf::from);
        let package_manager = match os {
            TargetOs::Windows => None,
            TargetOs::MacOs => command_in_dirs("brew", &dirs).then_some(PackageManager::Brew),
            TargetOs::Linux => [
                ("pacman", PackageManager::Pacman),
                ("apt", PackageManager::Apt),
                ("dnf", PackageManager::Dnf),
                ("zypper", PackageManager::Zypper),
            ]
            .into_iter()
            .find(|(name, _)| command_in_dirs(name, &dirs))
            .map(|(_, manager)| manager),
        };
        Self {
            current_shell: shell_name(current_shell).to_string(),
            zsh_available: command_in_dirs("zsh", &dirs),
            bash_available: command_in_dirs("bash", &dirs),
            pwsh_available: command_in_dirs("pwsh", &dirs),
            git_available: command_in_dirs("git", &dirs),
            winget_available: command_in_dirs("winget", &dirs),
            package_manager,
            ohmybash_installed: home_dir_exists(
                env_dir("OSH").as_deref(),
                home.as_deref(),
                ".oh-my-bash",
            ),
            ohmyzsh_installed: home_dir_exists(
                env_dir("ZSH").as_deref(),
                home.as_deref(),
                ".oh-my-zsh",
            ),
            ohmyposh_installed: command_in_dirs("oh-my-posh", &dirs),
        }
    }
}

/// File name of a shell path without a Windows `.exe` suffix.
fn shell_name(shell: &str) -> &str {
    let name = shell.rsplit(['/', '\\']).next().unwrap_or(shell);
    name.strip_suffix(".exe").unwrap_or(name)
}

fn home_dir_exists(env_dir: Option<&Path>, home: Option<&Path>, dir_name: &str) -> bool {
    env_dir.is_some_and(Path::is_dir) || home.is_some_and(|home| home.join(dir_name).is_dir())
}

/// Whether an environment can be installed right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Installed,
    Available,
    /// Cannot be installed here; the text says why and what to do.
    Blocked(String),
}

/// One command of an install, shown to the user before anything runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub label: &'static str,
    /// Exact text typed into the terminal.
    pub command: String,
}

/// Everything shown on the confirmation screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub summary: &'static str,
    /// Page the framework command comes from, so the user can read it.
    pub source: &'static str,
    /// Commands run in order; a failing step stops the rest.
    pub steps: Vec<Step>,
    /// A consequence the user must know before confirming.
    pub warning: Option<&'static str>,
    /// Manual step that remains after the install.
    pub after: &'static str,
}

/// One row of the setup menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub tool: Tool,
    pub name: &'static str,
    pub status: Status,
    /// True when this environment targets the shell the user runs today.
    pub current_shell: bool,
    /// Present only when `status` is [`Status::Available`].
    pub plan: Option<Plan>,
}

/// Something an environment needs before its framework can be installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    Bash,
    Zsh,
    PowerShell,
    Git,
}

impl Need {
    fn name(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::PowerShell => "PowerShell (pwsh)",
            Self::Git => "git",
        }
    }

    fn package(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::Zsh => "zsh",
            Self::PowerShell => "powershell",
            Self::Git => "git",
        }
    }

    fn present(self, probe: &Probe) -> bool {
        match self {
            Self::Bash => probe.bash_available,
            Self::Zsh => probe.zsh_available,
            Self::PowerShell => probe.pwsh_available,
            Self::Git => probe.git_available,
        }
    }
}

const WINGET_POWERSHELL: &str = "winget install --id Microsoft.PowerShell --source winget";
const OH_MY_ZSH_URL: &str =
    "https://raw.githubusercontent.com/ohmyzsh/ohmyzsh/master/tools/install.sh";
const OH_MY_BASH_URL: &str =
    "https://raw.githubusercontent.com/ohmybash/oh-my-bash/master/tools/install.sh";

/// Steps that install every missing `needs` entry, or why that is impossible.
fn prerequisite_steps(os: TargetOs, probe: &Probe, needs: &[Need]) -> Result<Vec<Step>, String> {
    let missing: Vec<Need> = needs
        .iter()
        .copied()
        .filter(|need| !need.present(probe))
        .collect();
    if missing.is_empty() {
        return Ok(Vec::new());
    }
    let names: Vec<&str> = missing.iter().map(|need| need.name()).collect();
    if os == TargetOs::Windows {
        // PowerShell is the only prerequisite Windows environments have.
        return if probe.winget_available {
            Ok(vec![Step {
                label: "Install PowerShell 7",
                command: WINGET_POWERSHELL.to_string(),
            }])
        } else {
            Err(format!(
                "{} is missing and winget was not found; install App Installer from the \
                 Microsoft Store first",
                names.join(", ")
            ))
        };
    }
    match probe.package_manager {
        Some(manager) => {
            let packages: Vec<&str> = missing.iter().map(|need| need.package()).collect();
            Ok(vec![Step {
                label: "Install prerequisites",
                command: manager.install_command(&packages),
            }])
        }
        None => Err(format!(
            "{} is missing; install it with your package manager first",
            names.join(", ")
        )),
    }
}

/// The menu rows for `os`, the user's current shell first.
pub fn items(os: TargetOs, probe: &Probe) -> Vec<Item> {
    let mut items = match os {
        TargetOs::Linux => vec![
            oh_my_bash(os, probe),
            oh_my_zsh(os, probe),
            oh_my_posh(os, probe),
        ],
        TargetOs::MacOs => vec![
            oh_my_zsh(os, probe),
            oh_my_bash(os, probe),
            oh_my_posh(os, probe),
        ],
        TargetOs::Windows => vec![oh_my_posh(os, probe)],
    };
    // Stable sort: the entry for the shell in use moves up, the rest keep order.
    items.sort_by_key(|item| !item.current_shell);
    items
}

/// Combine prerequisite and framework steps into a status and plan.
fn assemble(
    installed: bool,
    prerequisites: Result<Vec<Step>, String>,
    framework: Step,
    meta: impl FnOnce(Vec<Step>) -> Plan,
) -> (Status, Option<Plan>) {
    if installed {
        return (Status::Installed, None);
    }
    match prerequisites {
        Err(reason) => (Status::Blocked(reason), None),
        Ok(mut steps) => {
            steps.push(framework);
            (Status::Available, Some(meta(steps)))
        }
    }
}

fn oh_my_bash(os: TargetOs, probe: &Probe) -> Item {
    let prerequisites = prerequisite_steps(os, probe, &[Need::Bash, Need::Git]);
    let framework = Step {
        label: "Install oh-my-bash",
        command: format!("bash -c \"$(curl -fsSL {OH_MY_BASH_URL})\" --unattended"),
    };
    let (status, plan) = assemble(
        probe.ohmybash_installed,
        prerequisites,
        framework,
        |steps| Plan {
            summary: "Bash framework with themes and plugins.",
            source: "https://github.com/ohmybash/oh-my-bash#unattended-install",
            steps,
            warning: Some(
                "This replaces ~/.bashrc with Oh My Bash's template. Your original is \
                 backed up as ~/.bashrc.omb-<timestamp>.",
            ),
            after: "Open a new Bash session and choose a theme with OSH_THEME in ~/.bashrc.",
        },
    );
    Item {
        tool: Tool::OhMyBash,
        name: "bash + oh-my-bash",
        status,
        current_shell: probe.current_shell == "bash",
        plan,
    }
}

fn oh_my_zsh(os: TargetOs, probe: &Probe) -> Item {
    let prerequisites = prerequisite_steps(os, probe, &[Need::Zsh, Need::Git]);
    let framework = Step {
        label: "Install oh-my-zsh",
        // CHSH defaults to yes upstream; only --unattended keeps the login shell.
        command: format!(
            "KEEP_ZSHRC=yes sh -c \"$(curl -fsSL {OH_MY_ZSH_URL})\" \"\" --unattended"
        ),
    };
    let (status, plan) = assemble(probe.ohmyzsh_installed, prerequisites, framework, |steps| {
        Plan {
            summary: "Zsh framework with themes and plugins. --unattended keeps your \
                      current shell and an existing ~/.zshrc untouched.",
            source: "https://github.com/ohmyzsh/ohmyzsh#unattended-install",
            steps,
            warning: None,
            after: "Pick zsh with Ctrl+Shift+S, then set zsh_theme under [shell_integration].",
        }
    });
    Item {
        tool: Tool::OhMyZsh,
        name: "zsh + oh-my-zsh",
        status,
        current_shell: probe.current_shell == "zsh",
        plan,
    }
}

fn oh_my_posh(os: TargetOs, probe: &Probe) -> Item {
    let (name, needs, command, source, after): (&str, &[Need], &str, &str, &str) = match os {
        TargetOs::Linux => (
            "oh-my-posh (any shell)",
            &[],
            "curl -s https://ohmyposh.dev/install.sh | bash -s",
            "https://ohmyposh.dev/docs/installation/linux",
            "Add eval \"$(oh-my-posh init bash)\" (or zsh) as the last line of your shell's \
             rc file, then restart the shell.",
        ),
        TargetOs::MacOs => (
            "oh-my-posh (any shell)",
            &[],
            "brew install jandedobbeleer/oh-my-posh/oh-my-posh",
            "https://ohmyposh.dev/docs/installation/macos",
            "Add eval \"$(oh-my-posh init zsh)\" as the last line of ~/.zshrc, then restart \
             the shell.",
        ),
        TargetOs::Windows => (
            "PowerShell + oh-my-posh",
            &[Need::PowerShell],
            "winget install JanDeDobbeleer.OhMyPosh --source winget",
            "https://ohmyposh.dev/docs/installation/windows",
            "Enable it in your PowerShell profile as described at \
             https://ohmyposh.dev/docs/installation/prompt, then restart the shell.",
        ),
    };
    let mut prerequisites = prerequisite_steps(os, probe, needs);
    // macOS installs through Homebrew, so it is a prerequisite there.
    if os == TargetOs::MacOs && probe.package_manager != Some(PackageManager::Brew) {
        prerequisites = Err("Homebrew was not found on PATH; see https://brew.sh".to_string());
    }
    // Both Windows installs go through winget, even when pwsh already exists.
    if os == TargetOs::Windows && !probe.winget_available {
        prerequisites = Err(
            "winget was not found; install App Installer from the Microsoft Store first"
                .to_string(),
        );
    }
    let framework = Step {
        label: "Install oh-my-posh",
        command: command.to_string(),
    };
    let (status, plan) = assemble(
        probe.ohmyposh_installed,
        prerequisites,
        framework,
        |steps| Plan {
            summary: "Cross-platform prompt engine for bash, zsh, fish and PowerShell. Needs \
                      a Nerd Font, which myTerm uses by default.",
            source,
            steps,
            warning: None,
            after,
        },
    );
    Item {
        tool: Tool::OhMyPosh,
        name,
        status,
        current_shell: os == TargetOs::Windows
            && matches!(probe.current_shell.as_str(), "pwsh" | "powershell"),
        plan,
    }
}

/// Join step commands into one line for the user's current shell.
///
/// POSIX shells, cmd and PowerShell 7 use `&&` so a failing step stops the
/// rest. Windows PowerShell 5.1 has no `&&`, so it uses `;`.
pub fn command_line(steps: &[String], shell: &str) -> String {
    let separator = if shell_name(shell).eq_ignore_ascii_case("powershell") {
        "; "
    } else {
        " && "
    };
    steps.join(separator)
}

/// What the application should do after a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupAction {
    /// Nothing besides redrawing.
    None,
    /// Close the menu.
    Close,
    /// Close the menu and type these commands, joined with
    /// [`command_line`] and followed by Enter, into the terminal.
    Run(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    List,
    Confirm(usize),
}

/// State of the setup overlay: a list, then a confirmation screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupMenu {
    os: TargetOs,
    items: Vec<Item>,
    selected: usize,
    view: View,
}

impl SetupMenu {
    pub fn new(os: TargetOs, items: Vec<Item>) -> Self {
        Self {
            os,
            items,
            selected: 0,
            view: View::List,
        }
    }

    /// Menu for this machine, given the shell the user runs today.
    pub fn detect(current_shell: &str) -> Self {
        let os = TargetOs::current();
        Self::new(os, items(os, &Probe::detect(os, current_shell)))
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

    /// Enter: open the confirmation for an available environment, or confirm it.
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
                Some(plan) => {
                    SetupAction::Run(plan.steps.iter().map(|s| s.command.clone()).collect())
                }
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
        write_line(grid, 0, "Set up your shell", title_attrs());
        write_line(
            grid,
            1,
            &format!(
                "Detected: {}   Up/Down move  Enter select  Esc close",
                self.os.label()
            ),
            dim_attrs(),
        );
        for (index, item) in self.items.iter().enumerate() {
            let status = match &item.status {
                Status::Installed => "installed",
                Status::Available => "not installed",
                Status::Blocked(_) => "unavailable",
            };
            let current = if item.current_shell {
                "  (your shell)"
            } else {
                ""
            };
            let text = format!(
                "{} {:<24} {status}{current}",
                if index == self.selected { '>' } else { ' ' },
                item.name
            );
            let attrs = if index == self.selected {
                title_attrs()
            } else {
                Default::default()
            };
            write_line(grid, index + 3, &text, attrs);
        }
        let detail = match self.items.get(self.selected).map(|item| &item.status) {
            Some(Status::Blocked(reason)) => Some(reason.as_str()),
            Some(Status::Installed) => Some("Already installed."),
            _ => None,
        };
        let mut row = self.items.len() + 4;
        if let Some(detail) = detail {
            row = write_wrapped(grid, row, detail, dim_attrs()) + 1;
        }
        if self.os == TargetOs::Windows {
            write_wrapped(
                grid,
                row,
                "oh-my-zsh and oh-my-bash need WSL or MSYS2, so they are not offered on \
                 native Windows.",
                dim_attrs(),
            );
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
        if let Some(warning) = plan.warning {
            let attrs = crate::cell::Attrs {
                bold: true,
                fg: crate::cell::Color::Rgb(0xf9, 0xe2, 0xaf),
                ..Default::default()
            };
            row = write_wrapped(grid, row + 1, &format!("Warning: {warning}"), attrs);
        }
        row = write_wrapped(
            grid,
            row + 1,
            &format!("Source: {}", plan.source),
            dim_attrs(),
        );
        row = write_wrapped(
            grid,
            row + 1,
            "These exact commands will be typed and run in this terminal, in order:",
            Default::default(),
        );
        let command_attrs = crate::cell::Attrs {
            fg: ACCENT,
            ..Default::default()
        };
        for (number, step) in plan.steps.iter().enumerate() {
            row = write_wrapped(
                grid,
                row,
                &format!("{}. {}", number + 1, step.label),
                Default::default(),
            );
            row = write_wrapped(grid, row, &format!("   {}", step.command), command_attrs);
        }
        row = write_wrapped(
            grid,
            row + 1,
            &format!("Afterwards: {}", plan.after),
            dim_attrs(),
        );
        write_line(grid, row + 1, "Enter run  Esc back", dim_attrs());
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

    /// A Linux box with everything present except the frameworks.
    fn linux_probe(shell: &str) -> Probe {
        Probe {
            current_shell: shell_name(shell).to_string(),
            zsh_available: true,
            bash_available: true,
            git_available: true,
            package_manager: Some(PackageManager::Pacman),
            ..Probe::default()
        }
    }

    fn commands(item: &Item) -> Vec<String> {
        item.plan
            .as_ref()
            .unwrap()
            .steps
            .iter()
            .map(|s| s.command.clone())
            .collect()
    }

    fn linux_menu(probe: &Probe) -> SetupMenu {
        SetupMenu::new(TargetOs::Linux, items(TargetOs::Linux, probe))
    }

    #[test]
    fn linux_offers_bash_zsh_and_posh_but_not_powershell_entries() {
        let items = items(TargetOs::Linux, &linux_probe("fish"));
        let tools: Vec<Tool> = items.iter().map(|i| i.tool).collect();
        assert_eq!(tools, [Tool::OhMyBash, Tool::OhMyZsh, Tool::OhMyPosh]);
        assert!(items.iter().all(|i| !i.name.contains("PowerShell")));
    }

    #[test]
    fn the_current_shell_environment_is_listed_first() {
        let zsh_user = items(TargetOs::Linux, &linux_probe("/usr/bin/zsh"));
        assert_eq!(zsh_user[0].tool, Tool::OhMyZsh);
        assert!(zsh_user[0].current_shell);

        let bash_user = items(TargetOs::Linux, &linux_probe("bash"));
        assert_eq!(bash_user[0].tool, Tool::OhMyBash);
        assert!(bash_user[0].current_shell);
    }

    #[test]
    fn a_bash_user_is_offered_oh_my_bash_with_the_documented_command() {
        let items = items(TargetOs::Linux, &linux_probe("bash"));
        let item = &items[0];
        assert_eq!(item.status, Status::Available);
        let command = commands(item).pop().unwrap();
        assert_eq!(
            command,
            "bash -c \"$(curl -fsSL \
             https://raw.githubusercontent.com/ohmybash/oh-my-bash/master/tools/install.sh)\" \
             --unattended"
        );
    }

    #[test]
    fn oh_my_bash_warns_that_bashrc_is_replaced() {
        let items = items(TargetOs::Linux, &linux_probe("bash"));
        let warning = items[0].plan.as_ref().unwrap().warning.unwrap();
        assert!(warning.contains("~/.bashrc") && warning.contains("backed up"));
    }

    #[test]
    fn oh_my_zsh_command_matches_the_documented_unattended_install() {
        let items = items(TargetOs::Linux, &linux_probe("zsh"));
        let command = commands(find(&items, Tool::OhMyZsh)).pop().unwrap();
        assert!(command.contains(OH_MY_ZSH_URL));
        // CHSH defaults to yes upstream; only --unattended keeps the shell.
        assert!(command.ends_with("--unattended"));
        assert!(command.starts_with("KEEP_ZSHRC=yes "));
    }

    #[test]
    fn missing_zsh_and_git_become_one_prerequisite_step_before_the_framework() {
        let probe = Probe {
            zsh_available: false,
            git_available: false,
            ..linux_probe("bash")
        };
        let items = items(TargetOs::Linux, &probe);
        let steps = commands(find(&items, Tool::OhMyZsh));
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0], "sudo pacman -S zsh git");
        assert!(steps[1].contains("ohmyzsh"));
    }

    #[test]
    fn prerequisite_command_follows_the_detected_package_manager() {
        for (manager, expected) in [
            (PackageManager::Apt, "sudo apt install zsh"),
            (PackageManager::Dnf, "sudo dnf install zsh"),
            (PackageManager::Zypper, "sudo zypper install zsh"),
        ] {
            let probe = Probe {
                zsh_available: false,
                package_manager: Some(manager),
                ..linux_probe("bash")
            };
            let items = items(TargetOs::Linux, &probe);
            assert_eq!(commands(find(&items, Tool::OhMyZsh))[0], expected);
        }
    }

    #[test]
    fn missing_prerequisite_without_a_package_manager_is_blocked_with_a_reason() {
        let probe = Probe {
            zsh_available: false,
            package_manager: None,
            ..linux_probe("bash")
        };
        let items = items(TargetOs::Linux, &probe);
        let item = find(&items, Tool::OhMyZsh);
        assert!(matches!(&item.status, Status::Blocked(r) if r.contains("zsh")));
        assert!(item.plan.is_none());
    }

    #[test]
    fn installed_environments_offer_no_plan() {
        let probe = Probe {
            ohmybash_installed: true,
            ohmyzsh_installed: true,
            ohmyposh_installed: true,
            ..linux_probe("bash")
        };
        for item in items(TargetOs::Linux, &probe) {
            assert_eq!(item.status, Status::Installed);
            assert!(item.plan.is_none());
        }
    }

    #[test]
    fn oh_my_posh_stays_available_on_linux_because_it_supports_it() {
        let items = items(TargetOs::Linux, &linux_probe("bash"));
        let item = find(&items, Tool::OhMyPosh);
        assert_eq!(item.status, Status::Available);
        assert_eq!(
            commands(item),
            ["curl -s https://ohmyposh.dev/install.sh | bash -s"]
        );
    }

    #[test]
    fn windows_offers_only_powershell_with_oh_my_posh() {
        let probe = Probe {
            current_shell: "powershell".to_string(),
            winget_available: true,
            ..Probe::default()
        };
        let items = items(TargetOs::Windows, &probe);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "PowerShell + oh-my-posh");
        assert!(items[0].current_shell);
    }

    #[test]
    fn windows_installs_powershell_first_when_it_is_missing() {
        let probe = Probe {
            winget_available: true,
            ..Probe::default()
        };
        let items = items(TargetOs::Windows, &probe);
        assert_eq!(
            commands(&items[0]),
            [
                "winget install --id Microsoft.PowerShell --source winget",
                "winget install JanDeDobbeleer.OhMyPosh --source winget",
            ]
        );
    }

    #[test]
    fn windows_skips_the_powershell_step_when_pwsh_exists() {
        let probe = Probe {
            pwsh_available: true,
            winget_available: true,
            ..Probe::default()
        };
        let items = items(TargetOs::Windows, &probe);
        assert_eq!(
            commands(&items[0]),
            ["winget install JanDeDobbeleer.OhMyPosh --source winget"]
        );
    }

    #[test]
    fn windows_without_winget_is_blocked() {
        let items = items(TargetOs::Windows, &Probe::default());
        assert!(matches!(&items[0].status, Status::Blocked(r) if r.contains("winget")));
    }

    #[test]
    fn macos_leads_with_zsh_and_needs_homebrew_for_oh_my_posh() {
        let probe = Probe {
            current_shell: "zsh".to_string(),
            zsh_available: true,
            bash_available: true,
            git_available: true,
            package_manager: None,
            ..Probe::default()
        };
        let listed = items(TargetOs::MacOs, &probe);
        assert_eq!(listed[0].tool, Tool::OhMyZsh);
        let posh = find(&listed, Tool::OhMyPosh);
        assert!(matches!(&posh.status, Status::Blocked(r) if r.contains("Homebrew")));

        let with_brew = Probe {
            package_manager: Some(PackageManager::Brew),
            ..probe
        };
        let listed = items(TargetOs::MacOs, &with_brew);
        assert_eq!(
            commands(find(&listed, Tool::OhMyPosh)),
            ["brew install jandedobbeleer/oh-my-posh/oh-my-posh"]
        );
    }

    #[test]
    fn command_line_uses_the_separator_the_shell_understands() {
        let steps = vec!["a".to_string(), "b".to_string()];
        assert_eq!(command_line(&steps, "/usr/bin/bash"), "a && b");
        assert_eq!(command_line(&steps, "pwsh"), "a && b");
        assert_eq!(command_line(&steps, "cmd.exe"), "a && b");
        assert_eq!(
            command_line(
                &steps,
                r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe"
            ),
            "a; b"
        );
    }

    #[test]
    fn enter_needs_a_confirmation_before_anything_runs() {
        let mut menu = linux_menu(&linux_probe("bash"));
        assert_eq!(menu.enter(), SetupAction::None);
        assert!(menu.is_confirming());
        match menu.enter() {
            SetupAction::Run(commands) => assert!(commands[0].contains("oh-my-bash")),
            other => panic!("expected Run, got {other:?}"),
        }
    }

    #[test]
    fn back_leaves_confirmation_then_closes() {
        let mut menu = linux_menu(&linux_probe("bash"));
        menu.enter();
        assert_eq!(menu.back(), SetupAction::None);
        assert!(!menu.is_confirming());
        assert_eq!(menu.back(), SetupAction::Close);
    }

    #[test]
    fn enter_on_blocked_or_installed_rows_does_nothing() {
        let probe = Probe {
            bash_available: false,
            package_manager: None,
            ohmyposh_installed: true,
            ..linux_probe("fish")
        };
        let mut menu = linux_menu(&probe);
        // bash + oh-my-bash is blocked (no package manager) and listed first.
        assert_eq!(menu.enter(), SetupAction::None);
        assert!(!menu.is_confirming());
        menu.select_previous(); // oh-my-posh: installed
        assert_eq!(menu.enter(), SetupAction::None);
        assert!(!menu.is_confirming());
    }

    #[test]
    fn selection_wraps_and_is_frozen_while_confirming() {
        let mut menu = linux_menu(&linux_probe("bash"));
        menu.select_previous();
        assert_eq!(menu.selected_index(), 2);
        menu.select_next();
        assert_eq!(menu.selected_index(), 0);
        menu.enter();
        menu.select_next();
        assert_eq!(menu.selected_index(), 0);
    }

    #[test]
    fn list_shows_the_detected_os_status_and_blocked_reason() {
        let probe = Probe {
            zsh_available: false,
            package_manager: None,
            ..linux_probe("zsh")
        };
        let menu = linux_menu(&probe);
        let text = screen(&menu.render(90, 14));
        assert!(text.contains("Detected: Linux"));
        assert!(text.contains("> zsh + oh-my-zsh"));
        assert!(text.contains("unavailable"));
        assert!(text.contains("(your shell)"));
        assert!(text.contains("zsh is missing; install it with your package manager first"));
    }

    #[test]
    fn windows_list_explains_why_unix_frameworks_are_absent() {
        let probe = Probe {
            winget_available: true,
            ..Probe::default()
        };
        let menu = SetupMenu::new(TargetOs::Windows, items(TargetOs::Windows, &probe));
        let text = screen(&menu.render(100, 12));
        assert!(text.contains("Detected: Windows"));
        assert!(text.contains("WSL or MSYS2"));
    }

    #[test]
    fn confirmation_shows_warning_every_step_and_wraps_without_loss() {
        let probe = Probe {
            git_available: false,
            ..linux_probe("bash")
        };
        let mut menu = linux_menu(&probe);
        menu.enter();
        let grid = menu.render(40, 40);
        let text = screen(&grid);
        assert!(text.contains("Warning:"));
        assert!(text.contains("1. Install prerequisites"));
        assert!(text.contains("2. Install oh-my-bash"));
        assert!(text.contains("Enter run  Esc back"));
        let flat = text.replace('\n', "");
        for command in commands(&menu.items()[0]) {
            assert!(flat.contains(command.as_str()), "missing: {command}");
        }
    }

    #[test]
    fn tiny_screens_do_not_panic() {
        let mut menu = linux_menu(&linux_probe("bash"));
        let _ = menu.render(5, 2);
        menu.enter();
        let _ = menu.render(5, 2);
    }

    #[test]
    fn framework_dirs_are_detected_from_the_env_var_or_home() {
        let base = std::env::temp_dir().join(format!("myterm-omz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("home/.oh-my-zsh")).unwrap();
        std::fs::create_dir_all(base.join("custom")).unwrap();

        let home = base.join("home");
        assert!(home_dir_exists(None, Some(&home), ".oh-my-zsh"));
        assert!(!home_dir_exists(None, Some(&home), ".oh-my-bash"));
        assert!(home_dir_exists(
            Some(&base.join("custom")),
            None,
            ".oh-my-bash"
        ));
        assert!(!home_dir_exists(None, None, ".oh-my-zsh"));

        std::fs::remove_dir_all(&base).unwrap();
    }
}
