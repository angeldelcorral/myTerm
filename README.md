# myTerm

A fast, native, cross-platform terminal emulator written in Rust.

myTerm is a from-scratch, MIT-licensed terminal focused on one thing: a small,
predictable, GPU-accelerated core that starts instantly and stays out of your
way. It is inspired by the ergonomics of iTerm2 but shares no code with it.

> **Status: 1.5.0.** The emulation core, PTY bridge, GPU renderer and the
> settings window are working and tested. See [Roadmap](#roadmap) for what is not here
> yet.

## Highlights

- **Native and fast.** `winit` + `wgpu` + `glyphon` render text directly on the
  GPU. No web view, no Electron, no runtime GC.
- **Cross-platform.** One codebase for Linux, Windows (ConPTY) and macOS
  (Unix PTY), powered by `portable-pty`.
- **Headless-testable core.** Terminal emulation lives in `myterm-core`, a pure
  library with no GUI or GPU dependencies. The frontend is a separate binary.
- **Configurable.** A small TOML config for shell, scrollback, font, window and
  theme.
- **MIT licensed.** Free for personal and commercial use.

## Architecture at a glance

```
crates/
├── core/   myterm-core  — VT parser, screen grid, scrollback, PTY, config
├── app/    myterm       — winit window, wgpu surface, glyphon text, input
└── installer/ myterm-installer — self-contained TUI installer that embeds myTerm
```

The PTY is read on a dedicated thread, parsed incrementally into a `Grid`, and
the UI is woken through a `winit` user event. Rendering only ever sees a grid
snapshot, so emulation and presentation can evolve independently.

See [`ARCHITECTURE.md`](ARCHITECTURE.md) for the details.

## Build and run

Requirements: a recent stable Rust toolchain (see `rust-toolchain.toml`) and a
GPU with Vulkan, Metal, DX12 or OpenGL support.

```sh
# Linux/macOS: install Rust if you don't have it
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

git clone <your-fork-url> myTerm
cd myTerm

cargo build --release -p myterm
./target/release/myterm
```

On Windows use `cargo build --release -p myterm` and run
`target\release\myterm.exe`. Building the GUI needs a desktop display session;
the core library builds and tests headlessly.

### Tests and lints

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

## Install

myTerm ships as a single self-contained installer per platform. It carries the
myTerm binary and its icon inside, so it needs no network once downloaded. It
shows a small interactive screen (install, update, uninstall) or runs
unattended with flags.

**Linux and macOS** (one line; checks the download's SHA-256 before running it):

```sh
curl -fsSL https://raw.githubusercontent.com/angeldelcorral/myTerm/main/install.sh | sh
```

**Windows:** download `myterm-installer-windows-x86_64.exe` from the
[latest release](https://github.com/angeldelcorral/myTerm/releases/latest) and
run it.

On a first install, the interactive screen first walks you through your shell,
and only shows what fits your system: which shell to use, whether to make it your
login shell, whether to install oh-my-bash / oh-my-zsh / oh-my-posh, whether to
add [ble.sh](https://github.com/akinomyoga/ble.sh) autocomplete to bash (built into
`~/.local` with `git` and `make`, or reused when already installed; it adds a
block at the top and one at the end of `~/.bashrc`), whether to
carry the `alias` and `export` lines of `~/.bashrc` over to `~/.zshrc` (when
switching to zsh; `~/.bashrc` is not changed), and whether to keep a backup of
your shell files under a name you choose (`~/.config/myterm/backups/<name>`).
A summary comes last and nothing runs before you confirm it. `Esc` goes back a
step and every question has a skip option that leaves your configuration as it
is. Updates and the unattended flags (`--yes`, `--dry-run`) skip this guide.

What it installs, for the current user only (no admin rights):

| System  | Result |
| ------- | ------ |
| Linux   | `~/.local/bin/myterm`, a launcher entry and the icon in every hicolor size |
| macOS   | `~/Applications/myTerm.app` (with `Info.plist` and the `.icns` icon) |
| Windows | `%LOCALAPPDATA%\Programs\myTerm` and a Start Menu shortcut with the icon |

An existing file with different contents is never overwritten silently: it is
kept next to the new one as `<name>.myterm-backup`. On macOS the backups go to
`~/Applications/myTerm-backups`, outside the app bundle, and backups that earlier
versions left inside the bundle are moved there.

```text
myterm-installer [OPTIONS]
  -y, --yes          Do not ask for confirmation
      --dry-run      Show what would happen without changing anything
      --uninstall    Remove what the installer put on this machine
      --prefix <DIR> Install somewhere else
  -h, --help         Show the help
  -V, --version      Show the installer version
```

Uninstall removes exactly the files listed on its confirmation screen and
leaves `*.myterm-backup` files in place. On macOS the installer signs the app
ad-hoc so it can hold permissions such as local network access; it is not
notarized, so Gatekeeper asks for confirmation the first time you open it.

### Build the installer yourself

The installer embeds the binary that exists when it is compiled, so build in
this order. `packaging/build.sh` does it for you:

```sh
packaging/build.sh                    # myterm first, then the installer
target/release/myterm-installer --dry-run
```

Do not run `cargo build -p myterm -p myterm-installer` in one command: Cargo
may compile them in parallel and the installer would embed a stale binary.
`packaging/ci/smoke.sh <installer> <myterm>` checks a built installer against
a temporary prefix, and CI runs it on Linux, macOS and Windows.

The icon lives in `assets/icon/` (`myterm.svg` is the master; run
`assets/icon/generate.sh` to rebuild the PNG, `.ico` and `.icns` files).
`packaging/linux/install.sh` is the older script-only installer for Linux.

## Command line

```
myterm [OPTIONS] [-e COMMAND [ARGS...]]
```

| Option | What it does |
|--------|--------------|
| `-e COMMAND [ARGS...]` | Run the command in the first tab instead of the shell (everything after `-e` belongs to it; `--` works the same) |
| `--working-directory DIR` | Start the first tab in `DIR` |
| `--app-id ID` | Set the window's Wayland `app_id` / X11 class, for window rules |
| `--title TITLE` | Set the window title |
| `--shortcuts` | Print every keyboard shortcut in effect and any problem with `[keys]` in `config.toml`; exit status 1 when there is one |
| `-h`, `--help` / `-V`, `--version` | Print the usage or the version |

### Default terminal (Linux)

Settings has a **Default terminal** row (and the welcome screen a `D` choice)
that puts myTerm first in `~/.config/xdg-terminals.list`, the list
`xdg-terminal-exec` reads when a launcher or file manager opens a terminal.
Other entries are kept, and switching it off removes only myTerm's line. It is
offered only when the desktop entry is installed.

## Configuration

Press `Ctrl+,` (`Cmd+,` on macOS), or click the cog at the left end of the tab
bar, to open the settings window, so you never have to edit a file. It is a
window of its own beside the terminal, with a sidebar of pages: **Terminal**
(shell, scrollback, default terminal), **Text** (font, picked from the installed ones, font size, bold text,
line height, ligatures), **Colors** (a preview
of terminal output, a preset and the text, background, cursor and selection
colors, applied to the terminal as you change them), **Window** (title, which
changes at once, the size the window opens with, and opacity), **Cursor**
(block, bar or underline, and blinking), **Keys** (every shortcut:
click one and press the new keys; `Backspace` removes it, `Esc` cancels, a chord
another command uses is refused, and **Reset all** restores the defaults),
**Shell themes** (the
oh-my-zsh, oh-my-bash and oh-my-posh themes found on this machine), **Updates**
(look for updates at startup, check now) and **About** (version and the config
file's location). Click a setting, or use `Up`/`Down` to pick one, `Left`/`Right`
to change it, `Enter` to toggle it, type a font name or press a button,
`Tab`/`PageUp`/`PageDown` to change page and `Esc` to close. Every change is
saved at once to the file below, keeping its comments. The shell and the themes
apply to new tabs; the font applies after a restart.

myTerm reads `$XDG_CONFIG_HOME/myterm/config.toml`, falling back to
`~/.config/myterm/config.toml`. A fully commented example lives in
[`docs/config.example.toml`](docs/config.example.toml).

```toml
shell = "/bin/zsh"          # optional; falls back to $SHELL, then /bin/sh
shell_args = ["-l"]
scrollback = 10000

# Extra environment variables for the shell (per-profile setup).
[env]
ZSH_THEME = "agnoster"

[shell_integration]
# oh-my-zsh (Linux/macOS) -> ZSH_THEME; oh-my-posh (Windows) -> POSH_THEME.
zsh_theme = "agnoster"
# oh_my_bash_theme = "agnoster"          # -> OSH_THEME (oh-my-bash)
# oh_my_posh_theme = "~/themes/clean.omp.json"

[font]
family = "monospace"
size = 14.0
bold = false
line_height = 1.3   # 1.0 to 2.0, times the font size
ligatures = true    # join pairs like -> or != when the font has them

[cursor]
shape = "block"     # "block", "bar" or "underline"
blink = false

[window]
width = 1024
height = 640
title = "myTerm"
opacity = 1.0       # 0.3 to 1.0; the background only, text stays solid

[update]
check = true   # false: never look for updates on your own

[theme]
foreground = "#d8dee9"
background = "#1e1e2e"
cursor = "#f5e0dc"
selection_background = "#89b4fa"   # fill behind selected text
selection_foreground = ""          # empty: black or white, whichever reads better
```

`[env]` is applied on top of the inherited environment. Theme values set in
`[shell_integration]` become `ZSH_THEME` / `POSH_THEME`, and explicit `[env]`
entries win. oh-my-zsh only honors `ZSH_THEME` when `~/.zshrc` does not hardcode
it; on native Windows, zsh does not run, so use oh-my-posh (or WSL/MSYS2).
`Config::available_shells()` lists shells detected on `PATH`.

If the file is missing or invalid, myTerm starts with built-in defaults.

## What works today

- Incremental VT/ANSI parser: CSI, SGR (16/256/truecolor), cursor movement,
  erase, insert/delete, scroll, UTF-8, sequences split across reads.
- Screen grid with cursor, scrollback and resize.
- Real PTY session (Unix PTY / Windows ConPTY) with keyboard input.
- Block cursor, GPU text rendering, configurable theme and font size.
- TOML configuration with defaults.
- Per-profile environment variables plus oh-my-zsh / oh-my-posh theme selection
  (`ZSH_THEME` / `POSH_THEME`) from config.
- Shell detection on `PATH` via `Config::available_shells()`.
- First-run welcome: when no `config.toml` exists, myTerm shows the detected OS
  and shell and lets you press `S` (choose a shell), `I` (set up shell tools) or
  `Enter` (continue). Dismissing it creates a minimal `config.toml` (a comment
  only, so defaults are not frozen) and it never appears again.
- Help screen: press `F1` (or `Ctrl+Shift+H`). It shows where `config.toml` lives and every
  shortcut for your platform; `Esc`, `Enter` or `F1` closes it.
- Set-up menu: press `Ctrl+Shift+O`. It detects your OS and current shell and
  offers only what fits: bash + oh-my-bash and zsh + oh-my-zsh on Linux/macOS,
  oh-my-posh (works on every OS) and, on Windows, PowerShell 7 + oh-my-posh
  (oh-my-zsh/oh-my-bash need WSL or MSYS2). Missing prerequisites (zsh, git,
  PowerShell) become a first step using your package manager or winget. It shows
  every exact command, its source and any warning (oh-my-bash replaces
  `~/.bashrc`, keeping a backup), and only after you confirm types them into your
  terminal so they run in plain sight and Ctrl+C stops them. myTerm downloads and
  edits nothing itself.
- Shell picker: press `Ctrl+Shift+S`, choose with Up/Down and Enter (Esc cancels)
  to restart the focused pane with another shell. The choice is saved as `shell` in
  `config.toml` (other keys and comments are preserved), so it applies on the
  next launch too.

- Updates in place. At every startup (in the background, and at most once every 10
  minutes so that opening several windows is cheap) myTerm asks GitHub whether
  a newer release exists and, if so, shows an update screen with the release notes and asks "Update now?": `Y` or `Enter` yes, `N` or
  `Esc` no (it asks again on the next check), `S` skip this version.
  Choosing to update asks you to close myTerm, downloads the installer for your
  system, checks its SHA-256 against the checksum published with the release,
  closes myTerm, and the installer replaces the files and starts myTerm again.
  `Ctrl+Shift+U` checks right away, ignoring the 10-minute limit and any skipped
  version. Only copies put there by the myTerm installer update in place; for
  any other copy (a distro package, a `cargo` build) the screen shows the release
  page instead. Turn the background check off with `[update] check = false` or
  `MYTERM_NO_UPDATE_CHECK=1`; nothing is ever downloaded without your
  confirmation. The installer keeps the binary it replaces
  as a `*.myterm-backup` file, so a bad update can be undone by hand. The skipped version and the
  time of the last check are kept in `update/state.json` beside `config.toml`.

- Tabs and split panes, all from the keyboard. Each tab and each pane runs its
  own shell. The tab bar is always visible, with a `+` after the last tab that
  opens a new one, and the window keeps a margin of two columns on each side.
  A tab says what its focused pane is doing: the program running in it (such as
  `opencode` or `claude`) or, at the prompt, the folder it is in. A tab that is
  not selected shortens a long folder to `.../last-folder`; a tab that gets the
  focus scrolls a long path once, like a marquee, and then keeps the last
  folder. Every tab has the same width, whatever it shows. The
  program name needs `/proc` (Linux) or `ps` (macOS); on Windows a tab shows
  the folder when the shell reports it, else the shell's name.

  | Action | Linux / Windows | macOS |
  | ------ | --------------- | ----- |
  | New tab | `Ctrl+Shift+T` | `Cmd+T` |
  | Close the focused pane (the last pane closes its tab) | `Ctrl+Shift+W` | `Cmd+W` |
  | Next / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` (also `Ctrl+PageDown` / `Ctrl+PageUp`) | `Ctrl+Tab` / `Ctrl+Shift+Tab`, `Cmd+Shift+]` / `Cmd+Shift+[` |
  | Go to tab 1-9 | `Alt+1` ... `Alt+9` | `Cmd+1` ... `Cmd+9` |
  | Split side by side | `Ctrl+Shift+D` | `Cmd+D` |
  | Split stacked | `Ctrl+Shift+E` | `Cmd+Shift+D` |
  | Turn the split holding the focused pane (side by side / stacked) | `Ctrl+Shift+R` | `Cmd+Shift+R` |
  | Move focus between panes | `Ctrl+Shift+Arrows` | `Cmd+Alt+Arrows` |
  | Resize the focused pane | `Ctrl+Shift+Alt+Arrows` | `Cmd+Ctrl+Arrows` |
  | Copy the selection | `Ctrl+Shift+C` | `Cmd+C` |
  | Paste | `Ctrl+Shift+V` | `Cmd+V` |
  | Type in every pane of the active tab (toggle) | `Ctrl+Shift+I` | `Cmd+Shift+I` |

  Only these combinations are taken: everything else, including `Ctrl+T`,
  `Ctrl+W`, `Ctrl+D` and `Ctrl+Arrows`, still reaches the program in the
  terminal. A pane that is too small is not split. When a shell exits, only its
  pane closes; the last pane closes the window. `Alt+1`..`Alt+9` (`Cmd+1`..`Cmd+9`
  on macOS) select a tab.

  While typing in every pane (`Ctrl+Shift+I`), all panes of the tab show the
  active frame and cursor, and keys and pastes go to each of them. Switching or
  opening tabs turns it off.

  **Change a shortcut** in the `[keys]` table of `config.toml`, by the command's
  name. The value is a chord (`"Ctrl+Alt+N"`), a list of chords, or `"none"` to
  leave the command without one. Modifiers are `Ctrl`, `Shift`, `Alt` and `Cmd`
  (also `Super`), in any order; keys are letters, digits, punctuation, `Tab`,
  `PageUp`, `PageDown`, `Left`/`Right`/`Up`/`Down` and `F1`..`F12`. A chord needs
  `Ctrl`, `Alt` or `Cmd` (or be an F key), so a plain letter keeps being typed.
  Commands: `new-tab`, `close-pane`, `next-tab`, `previous-tab`,
  `split-side-by-side`, `split-stacked`, `focus-left|right|up|down`,
  `resize-left|right|up|down`, `copy`, `paste`, `broadcast`, `settings`,
  `shell-picker`, `setup-menu`, `check-updates`, `help`.

  ```toml
  [keys]
  new-tab = "Ctrl+Alt+N"
  paste = ["Ctrl+Shift+V", "Alt+V"]
  broadcast = "none"
  ```

  Run `myterm --shortcuts` to see what is in effect and what is wrong: an
  unknown command, a chord that does not parse (the command keeps its default),
  or one chord claimed twice (a command you changed wins over a default). At
  startup the same problems are printed to stderr. File changes apply the next
  time myTerm starts.

- Mouse:
  - Drag to select text; double click selects a word, triple click a line. The
    selection is drawn highlighted and goes away when you type. Copy it with the
    shortcut above (it is not copied on its own). Pasting drops control
    characters, and line breaks arrive as Enter.
  - The wheel scrolls back through the history (3 lines per notch); typing, or
    pasting, returns to the live screen.
  - Click a tab to select it, click a pane to focus it, and drag the line between
    two panes to resize them. Every pane has a header: click its `×` to close
    the pane, or drag the header onto another pane to move it beside that pane
    (drop on a side) or swap places with it (drop on the middle).
  - Programs that ask for the mouse (`CSI ? 1000`, `1002` or `1003`, with `1006`
    for SGR) receive clicks, drags and the wheel instead. Hold `Shift` to select
    text anyway.
  - On the alternate screen (vim, less, tmux), when the program did not ask for
    the mouse, the wheel sends Up/Down arrow keys instead of scrolling history.
  - Limits: wrapped lines copy with a line break at each row end.

- Full-screen programs: the alternate screen (`CSI ? 1049`, `1047`, `47`) and
  scroll regions (`CSI t ; b r`) are supported, so vim, less and tmux draw and
  restore the screen as they should. Bracketed paste (`? 2004`), application
  cursor keys (`? 1`) and cursor visibility (`? 25`) are honored too.

## Roadmap

Planned, not yet implemented:

- Answers to terminal queries (device attributes, cursor position, colors): a
  program that asks, such as Neovim for the background color, gets no reply.
- **Automatic prompt activation.** After installing oh-my-posh or oh-my-zsh you
  still add the init line to your shell profile yourself; the menu tells you
  which one.
- Font fallback chains, a minimum text contrast and window padding settings.
- HiDPI polish.
- Windows and macOS release packaging.

## Contributing

Contributions are welcome. Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) and
our [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) first. For security issues use
[`SECURITY.md`](SECURITY.md), never a public issue.

## License

MIT. See [`LICENSE`](LICENSE).
