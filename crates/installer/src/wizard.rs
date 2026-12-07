//! The guided shell setup: which shell, which framework, what to back up and
//! carry over, then a summary. A pure state machine (no I/O) so every path can
//! be tested; `tui` draws it and `shellsetup` applies its result.

use std::path::PathBuf;

use myterm_core::setup::{self, Item, Probe, Status, TargetOs, Tool};
use myterm_core::Config;

use crate::plan::Env;

use crate::shellsetup::{self, Cmd, Extras};
use crate::tui::Key;

/// What the wizard needs to know about this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inputs {
    pub os: TargetOs,
    pub home: PathBuf,
    pub config_path: PathBuf,
    /// File name of the shell the user runs today (for example `bash`).
    pub current_shell: String,
    /// Shells found on `PATH`.
    pub shells: Vec<String>,
    /// Frameworks the system can offer, from `myterm_core::setup::items`.
    pub items: Vec<Item>,
    /// Used to name the default backup.
    pub stamp: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Shell,
    Login,
    Framework,
    Migrate,
    Backup,
    BackupName,
    Summary,
}

const ORDER: [Step; 7] = [
    Step::Shell,
    Step::Login,
    Step::Framework,
    Step::Migrate,
    Step::Backup,
    Step::BackupName,
    Step::Summary,
];

/// Today's date as `YYYYMMDD`, from the system clock (UTC).
fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = (secs / 86_400) as i64;
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}")
}

/// Inspect this machine: operating system, shells, what is already installed.
pub fn detect(env: &Env) -> Inputs {
    let os = TargetOs::current();
    let current = std::env::var("SHELL").unwrap_or_default();
    let probe = Probe::detect(os, &current);
    Inputs {
        os,
        home: env.home.clone(),
        config_path: Config::default_path(),
        current_shell: probe.current_shell.clone(),
        shells: Config::available_shells(),
        items: setup::items(os, &probe),
        stamp: today(),
    }
}

/// What a key press asks the installer to do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Stay,
    /// Back from the first step: return to the main menu.
    Leave,
    /// Summary confirmed: install and apply.
    Confirm,
}

/// One selectable row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opt {
    pub label: String,
    pub detail: String,
    pub enabled: bool,
}

fn opt(label: impl Into<String>, detail: impl Into<String>) -> Opt {
    Opt {
        label: label.into(),
        detail: detail.into(),
        enabled: true,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wizard {
    inputs: Inputs,
    pub step: Step,
    history: Vec<Step>,
    pub cursor: usize,
    /// Shell picked; `None` keeps the current one.
    shell: Option<String>,
    login: bool,
    framework: Option<Tool>,
    migrate: bool,
    backup: bool,
    pub name: String,
    pub error: Option<String>,
}

fn tool_for(shell: &str) -> Option<Tool> {
    match shell {
        "bash" => Some(Tool::OhMyBash),
        "zsh" => Some(Tool::OhMyZsh),
        _ => None,
    }
}

impl Wizard {
    pub fn new(inputs: Inputs) -> Self {
        let name = shellsetup::default_backup_name(&inputs.stamp);
        let mut wizard = Self {
            inputs,
            step: Step::Shell,
            history: Vec::new(),
            cursor: 0,
            shell: None,
            login: false,
            framework: None,
            migrate: false,
            backup: true,
            name,
            error: None,
        };
        wizard.cursor = wizard.default_cursor();
        wizard
    }

    pub fn inputs(&self) -> &Inputs {
        &self.inputs
    }

    /// Shell the user ends up with in myTerm.
    pub fn target_shell(&self) -> &str {
        self.shell.as_deref().unwrap_or(&self.inputs.current_shell)
    }

    fn has_bashrc(&self) -> bool {
        self.inputs.home.join(".bashrc").is_file()
    }

    fn applicable(&self, step: Step) -> bool {
        match step {
            Step::Shell | Step::Summary => true,
            Step::Login => {
                self.shell.is_some()
                    && self.inputs.os != TargetOs::Windows
                    && self.shell.as_deref() != Some(self.inputs.current_shell.as_str())
            }
            Step::Framework => self.framework_items().next().is_some(),
            Step::Migrate => {
                self.shell.as_deref() == Some("zsh")
                    && self.inputs.current_shell == "bash"
                    && self.has_bashrc()
                    && !shellsetup::plan_migration(&self.bashrc_text())
                        .kept
                        .is_empty()
            }
            Step::Backup => self.changes_anything(),
            Step::BackupName => self.changes_anything() && self.backup,
        }
    }

    fn changes_anything(&self) -> bool {
        self.shell.is_some() || self.framework.is_some() || self.migrate
    }

    fn bashrc_text(&self) -> String {
        std::fs::read_to_string(self.inputs.home.join(".bashrc")).unwrap_or_default()
    }

    /// Frameworks that fit the shell the user will end up with.
    fn framework_items(&self) -> impl Iterator<Item = &Item> {
        let shell = self.target_shell().to_string();
        self.inputs
            .items
            .iter()
            .filter(move |item| item.tool == Tool::OhMyPosh || tool_for(&shell) == Some(item.tool))
    }

    pub fn options(&self) -> Vec<Opt> {
        match self.step {
            Step::Shell => {
                let mut rows = vec![opt(
                    format!(
                        "Keep {}",
                        if self.inputs.current_shell.is_empty() {
                            "my current shell"
                        } else {
                            &self.inputs.current_shell
                        }
                    ),
                    "skip: your current shell and its configuration stay as they are",
                )];
                rows.extend(
                    self.inputs
                        .shells
                        .iter()
                        .filter(|s| **s != self.inputs.current_shell)
                        .map(|s| opt(s.clone(), "use it in myTerm")),
                );
                rows
            }
            Step::Login => vec![
                opt(
                    "No",
                    "only myTerm opens it; the rest of the system is unchanged",
                ),
                opt(
                    format!("Yes, make {} my login shell", self.target_shell()),
                    "runs chsh; it may ask for your password",
                ),
            ],
            Step::Framework => {
                let mut rows: Vec<Opt> = self
                    .framework_items()
                    .map(|item| match &item.status {
                        Status::Available => opt(item.name, "install it"),
                        Status::Installed => Opt {
                            label: item.name.to_string(),
                            detail: "already installed".into(),
                            enabled: false,
                        },
                        Status::Blocked(why) => Opt {
                            label: item.name.to_string(),
                            detail: why.clone(),
                            enabled: false,
                        },
                    })
                    .collect();
                rows.push(opt("None", "skip: install no framework"));
                rows
            }
            Step::Migrate => vec![
                opt(
                    "Yes, carry over my aliases and exports",
                    "~/.bashrc is not changed; the lines go to the end of ~/.zshrc",
                ),
                opt("No", "skip: start zsh without them"),
            ],
            Step::Backup => vec![
                opt("Yes, back up my shell files", "you choose the name next"),
                opt("No", "skip: change files without a copy"),
            ],
            Step::BackupName | Step::Summary => Vec::new(),
        }
    }

    /// Row that is highlighted when a step opens: the safe or expected one.
    fn default_cursor(&self) -> usize {
        match self.step {
            Step::Framework => self.options().len().saturating_sub(1),
            _ => 0,
        }
    }

    pub fn is_typing(&self) -> bool {
        self.step == Step::BackupName
    }

    fn go(&mut self, from: Step) {
        let next = ORDER
            .iter()
            .skip_while(|s| **s != from)
            .skip(1)
            .copied()
            .find(|s| self.applicable(*s))
            .unwrap_or(Step::Summary);
        self.history.push(from);
        self.step = next;
        self.cursor = self.default_cursor();
        self.error = None;
    }

    fn back(&mut self) -> Flow {
        match self.history.pop() {
            Some(previous) => {
                self.step = previous;
                self.cursor = self.default_cursor();
                self.error = None;
                Flow::Stay
            }
            None => Flow::Leave,
        }
    }

    pub fn update(&mut self, key: Key) -> Flow {
        if key == Key::Back {
            return self.back();
        }
        if self.step == Step::BackupName {
            return self.update_name(key);
        }
        let count = self.options().len().max(1);
        match key {
            Key::Down => self.cursor = (self.cursor + 1) % count,
            Key::Up => self.cursor = (self.cursor + count - 1) % count,
            Key::Enter => return self.choose(),
            _ => {}
        }
        Flow::Stay
    }

    fn update_name(&mut self, key: Key) -> Flow {
        match key {
            Key::Char(c) if self.name.len() < 64 => self.name.push(c),
            Key::Backspace => {
                self.name.pop();
            }
            Key::Enter => {
                if shellsetup::valid_backup_name(&self.name) {
                    self.go(Step::BackupName);
                } else {
                    self.error = Some(
                        "Use letters, digits, `.`, `_` or `-` (not starting with a dot).".into(),
                    );
                }
            }
            _ => {}
        }
        Flow::Stay
    }

    fn choose(&mut self) -> Flow {
        let rows = self.options();
        if rows.get(self.cursor).is_some_and(|row| !row.enabled) {
            return Flow::Stay;
        }
        match self.step {
            Step::Shell => {
                let picked = (self.cursor > 0).then(|| rows[self.cursor].label.clone());
                self.shell = picked;
                // A different shell invalidates what was chosen for the last one.
                self.framework = None;
                self.login = false;
                self.migrate = false;
                self.go(Step::Shell);
            }
            Step::Login => {
                self.login = self.cursor == 1;
                self.go(Step::Login);
            }
            Step::Framework => {
                let items: Vec<Tool> = self.framework_items().map(|i| i.tool).collect();
                self.framework = items.get(self.cursor).copied();
                self.go(Step::Framework);
            }
            Step::Migrate => {
                self.migrate = self.cursor == 0;
                self.go(Step::Migrate);
            }
            Step::Backup => {
                self.backup = self.cursor == 0;
                self.go(Step::Backup);
            }
            Step::Summary => return Flow::Confirm,
            Step::BackupName => {}
        }
        Flow::Stay
    }

    /// Everything to do besides copying myTerm's own files.
    pub fn extras(&self) -> Extras {
        let framework = self
            .framework
            .and_then(|tool| self.inputs.items.iter().find(|i| i.tool == tool));
        let commands = framework
            .and_then(|item| item.plan.as_ref())
            .map(|plan| {
                plan.steps
                    .iter()
                    .map(|s| Cmd {
                        label: s.label.to_string(),
                        command: s.command.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let shell = self.shell.clone();
        Extras {
            backup: (self.changes_anything() && self.backup).then(|| self.name.clone()),
            commands,
            migrate: self.migrate,
            save_shell: shell.clone(),
            login_shell: shell.filter(|_| self.login).map(|s| Cmd {
                label: format!("Make {s} the login shell"),
                command: format!("chsh -s \"$(command -v {s})\""),
            }),
        }
    }

    /// Lines for the summary screen.
    pub fn summary(&self) -> Vec<String> {
        let extras = self.extras();
        let mut lines = vec![format!("System: {}", self.inputs.os.label())];
        lines.push(match &self.shell {
            Some(shell) => format!("Shell: {shell} (was {})", self.inputs.current_shell),
            None => format!("Shell: keep {}", self.inputs.current_shell),
        });
        if extras.login_shell.is_some() {
            lines.push("Login shell: change it for the whole system".to_string());
        }
        lines.push(
            match self
                .framework
                .and_then(|t| self.inputs.items.iter().find(|i| i.tool == t))
            {
                Some(item) => format!("Framework: {}", item.name),
                None => "Framework: none".to_string(),
            },
        );
        for cmd in &extras.commands {
            lines.push(format!("  runs: {}", cmd.command));
        }
        if self.migrate {
            let plan = shellsetup::plan_migration(&self.bashrc_text());
            lines.push(format!(
                "Migrate: {} alias/export lines from ~/.bashrc to ~/.zshrc ({} other lines stay in ~/.bashrc)",
                plan.kept.len(),
                plan.skipped
            ));
        }
        lines.push(match &extras.backup {
            Some(name) => format!(
                "Backup: {} ({} files)",
                shellsetup::backup_dir(&self.inputs.home, name).display(),
                shellsetup::files_to_backup(&self.inputs.home).len()
            ),
            None => "Backup: none".to_string(),
        });
        if extras.is_empty() {
            lines.push("Your shell configuration will not be touched.".to_string());
        }
        lines
    }

    /// Title and short question for the current step.
    pub fn heading(&self) -> (&'static str, &'static str) {
        match self.step {
            Step::Shell => ("Step 1: shell", "Which shell do you want to use in myTerm?"),
            Step::Login => (
                "Login shell",
                "Also make it your login shell for the whole system?",
            ),
            Step::Framework => ("Prompt framework", "Install a prompt framework for it?"),
            Step::Migrate => (
                "Migration",
                "Carry your aliases and exports from bash over to zsh?",
            ),
            Step::Backup => ("Backup", "Keep a copy of your current shell files first?"),
            Step::BackupName => ("Backup name", "Name the backup:"),
            Step::Summary => ("Summary", "This is what will happen. Nothing has run yet."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use myterm_core::setup::{Plan, Step as SetupStep};
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    fn home(bashrc: Option<&str>) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "myterm-wizard-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(text) = bashrc {
            std::fs::write(dir.join(".bashrc"), text).unwrap();
        }
        dir
    }

    fn item(tool: Tool, name: &'static str, status: Status) -> Item {
        let plan = matches!(status, Status::Available).then(|| Plan {
            summary: "s",
            source: "u",
            steps: vec![SetupStep {
                label: "Install it",
                command: format!("install {name}"),
            }],
            warning: None,
            after: "",
        });
        Item {
            tool,
            name,
            status,
            current_shell: false,
            plan,
        }
    }

    fn inputs(home: PathBuf, current: &str) -> Inputs {
        Inputs {
            os: TargetOs::Linux,
            config_path: home.join(".config/myterm/config.toml"),
            home,
            current_shell: current.into(),
            shells: vec!["bash".into(), "zsh".into(), "fish".into()],
            items: vec![
                item(Tool::OhMyBash, "bash + oh-my-bash", Status::Available),
                item(Tool::OhMyZsh, "zsh + oh-my-zsh", Status::Available),
                item(
                    Tool::OhMyPosh,
                    "oh-my-posh",
                    Status::Blocked("needs curl".into()),
                ),
            ],
            stamp: "20261207".into(),
        }
    }

    fn press(w: &mut Wizard, keys: &[Key]) -> Flow {
        let mut flow = Flow::Stay;
        for key in keys {
            flow = w.update(*key);
        }
        flow
    }

    fn labels(w: &Wizard) -> Vec<String> {
        w.options().into_iter().map(|o| o.label).collect()
    }

    #[test]
    fn it_starts_at_the_shell_with_the_current_one_to_keep() {
        let w = Wizard::new(inputs(home(None), "bash"));
        assert_eq!(w.step, Step::Shell);
        assert_eq!(labels(&w), vec!["Keep bash", "zsh", "fish"]);
        assert_eq!(w.cursor, 0);
    }

    #[test]
    fn keeping_everything_touches_nothing() {
        let mut w = Wizard::new(inputs(home(Some("alias a=b\n")), "bash"));
        // Keep bash, then pick "None" for the framework.
        press(&mut w, &[Key::Enter]);
        assert_eq!(w.step, Step::Framework);
        assert_eq!(w.cursor, w.options().len() - 1, "None is preselected");
        press(&mut w, &[Key::Enter]);
        assert_eq!(w.step, Step::Summary);
        assert!(w.extras().is_empty());
        assert_eq!(w.extras().backup, None);
        assert!(w
            .summary()
            .iter()
            .any(|l| l.contains("will not be touched")));
        assert_eq!(press(&mut w, &[Key::Enter]), Flow::Confirm);
    }

    #[test]
    fn switching_to_zsh_walks_every_applicable_step() {
        let mut w = Wizard::new(inputs(home(Some("alias ll='ls -la'\n")), "bash"));
        press(&mut w, &[Key::Down, Key::Enter]); // zsh
        assert_eq!(w.step, Step::Login);
        press(&mut w, &[Key::Down, Key::Enter]); // yes, login shell
        assert_eq!(w.step, Step::Framework);
        // Only the zsh framework and oh-my-posh fit zsh.
        assert_eq!(labels(&w), vec!["zsh + oh-my-zsh", "oh-my-posh", "None"]);
        press(&mut w, &[Key::Up, Key::Up, Key::Enter]); // oh-my-zsh
        assert_eq!(w.step, Step::Migrate);
        press(&mut w, &[Key::Enter]); // yes
        assert_eq!(w.step, Step::Backup);
        press(&mut w, &[Key::Enter]); // yes
        assert_eq!(w.step, Step::BackupName);
        assert_eq!(w.name, "shell-backup-20261207");
        press(&mut w, &[Key::Enter]);
        assert_eq!(w.step, Step::Summary);

        let extras = w.extras();
        assert_eq!(extras.backup.as_deref(), Some("shell-backup-20261207"));
        assert_eq!(extras.commands[0].command, "install zsh + oh-my-zsh");
        assert!(extras.migrate);
        assert_eq!(extras.save_shell.as_deref(), Some("zsh"));
        assert!(extras.login_shell.unwrap().command.contains("chsh -s"));
        let summary = w.summary().join("\n");
        assert!(summary.contains("Shell: zsh (was bash)"));
        assert!(summary.contains("Migrate: 1 alias/export lines"));
    }

    #[test]
    fn a_blocked_framework_cannot_be_chosen() {
        let mut w = Wizard::new(inputs(home(None), "fish"));
        press(&mut w, &[Key::Enter]); // keep fish
        assert_eq!(labels(&w), vec!["oh-my-posh", "None"]);
        press(&mut w, &[Key::Up, Key::Enter]); // cursor on oh-my-posh (blocked)
        assert_eq!(w.step, Step::Framework);
    }

    #[test]
    fn migration_is_not_offered_without_a_bashrc_or_from_another_shell() {
        let mut w = Wizard::new(inputs(home(None), "bash"));
        press(&mut w, &[Key::Down, Key::Enter, Key::Enter]); // zsh, login no
        press(&mut w, &[Key::Up, Key::Up, Key::Enter]);
        assert_eq!(w.step, Step::Backup, "no ~/.bashrc, so no Migrate step");

        let mut w = Wizard::new(inputs(home(Some("alias a=b\n")), "fish"));
        press(&mut w, &[Key::Down, Key::Down, Key::Enter]); // zsh? list is bash, zsh
        assert_ne!(w.step, Step::Migrate);
    }

    #[test]
    fn back_returns_step_by_step_and_leaves_from_the_first() {
        let mut w = Wizard::new(inputs(home(None), "bash"));
        assert_eq!(press(&mut w, &[Key::Back]), Flow::Leave);
        press(&mut w, &[Key::Down, Key::Enter]); // zsh -> Login
        assert_eq!(w.step, Step::Login);
        assert_eq!(press(&mut w, &[Key::Back]), Flow::Stay);
        assert_eq!(w.step, Step::Shell);
    }

    #[test]
    fn changing_the_shell_discards_choices_made_for_the_previous_one() {
        let mut w = Wizard::new(inputs(home(None), "bash"));
        press(&mut w, &[Key::Down, Key::Enter, Key::Enter]); // zsh, login no
        press(&mut w, &[Key::Up, Key::Up, Key::Enter]); // oh-my-zsh
        press(&mut w, &[Key::Back, Key::Back, Key::Back]); // back to Shell
        assert_eq!(w.step, Step::Shell);
        press(&mut w, &[Key::Enter]); // keep bash
        assert_eq!(w.extras().commands, Vec::new());
        assert_eq!(w.extras().save_shell, None);
    }

    #[test]
    fn the_backup_name_is_typed_and_validated() {
        let mut w = Wizard::new(inputs(home(None), "bash"));
        press(&mut w, &[Key::Down, Key::Enter, Key::Enter]); // zsh, login no
        press(&mut w, &[Key::Up, Key::Up, Key::Enter, Key::Enter]); // oh-my-zsh, backup yes
        assert_eq!(w.step, Step::BackupName);
        assert!(w.is_typing());
        for _ in 0..w.name.len() {
            w.update(Key::Backspace);
        }
        press(&mut w, &[Key::Char('a'), Key::Char('/'), Key::Enter]);
        assert_eq!(w.step, Step::BackupName);
        assert!(w.error.is_some());
        w.update(Key::Backspace);
        press(&mut w, &[Key::Char('b'), Key::Enter]);
        assert_eq!(w.step, Step::Summary);
        assert_eq!(w.extras().backup.as_deref(), Some("ab"));
    }

    #[test]
    fn declining_the_backup_skips_the_name() {
        let mut w = Wizard::new(inputs(home(None), "bash"));
        press(&mut w, &[Key::Down, Key::Enter, Key::Enter]);
        press(&mut w, &[Key::Up, Key::Up, Key::Enter]);
        assert_eq!(w.step, Step::Backup);
        press(&mut w, &[Key::Down, Key::Enter]);
        assert_eq!(w.step, Step::Summary);
        assert_eq!(w.extras().backup, None);
    }

    #[test]
    fn windows_never_offers_the_login_shell() {
        let mut data = inputs(home(None), "powershell");
        data.os = TargetOs::Windows;
        data.shells = vec!["powershell".into(), "pwsh".into()];
        let mut w = Wizard::new(data);
        press(&mut w, &[Key::Down, Key::Enter]);
        assert_ne!(w.step, Step::Login);
    }
}
