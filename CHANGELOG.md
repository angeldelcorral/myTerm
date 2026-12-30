# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.5.0] - 2026-12-30

### Added

- `--app-id` and `--title` command-line options, and the matching
  `X-TerminalArg*` keys in the Linux desktop entry, so `xdg-terminal-exec` can
  pass them along.

## [1.4.1] - 2026-12-22

### Fixed

- macOS: updating no longer breaks local network access. The installer now
  writes `NSLocalNetworkUsageDescription` to `Info.plist` and signs `myTerm.app`
  ad-hoc, and keeps its backups in `myTerm-backups` outside the app bundle.

## [1.4.0] - 2026-12-19

### Added

- The shell step of the installer, the Ctrl+Shift+S picker and the Shell row in settings now explain pwsh (PowerShell 7) and powershell (Windows PowerShell 5.1), which read different profiles.

## [1.3.3] - 2026-12-19

### Fixed

- On Windows the shell showed an empty pane with no prompt: myTerm now answers the cursor position and device attribute queries that ConPTY waits for before printing.
- On Windows the default shell is now PowerShell 7 (pwsh) when installed, so its profile (oh-my-posh and the rest) is loaded; Windows PowerShell is the fallback.

## [1.3.2] - 2026-12-19

### Fixed

- On Windows, launching myTerm from Explorer or a launcher no longer opens an extra console window behind it. --help, --version and error output still reach the terminal that started it.

## [1.3.1] - 2026-12-18

### Fixed

- myTerm closed right after opening when launched from Explorer or a launcher on Windows: the default shell is now powershell.exe instead of /bin/sh.
- The config path and updater state no longer fall back to a relative path when HOME is unset; USERPROFILE is used instead.

## [1.3.0] - 2026-12-18

### Added

- A Matrix color preset (green on black) in the settings window.

## [1.2.9] - 2026-12-18

### Added

- Color rows in the settings window open a palette of greys and hues to click,
  besides typing the hex value.

### Fixed

- The settings cog in the tab bar is smaller and centered, no longer touching
  the bottom edge of the bar.

## [1.2.8] - 2026-12-18

### Fixed

- Saving a setting into a config file that is already invalid now says so and
  names the problem, instead of blaming the setting being saved.

## [1.2.7] - 2026-12-18

### Added

- The installer's shell setup offers ble.sh autocomplete for bash. It builds
  ble.sh into `~/.local` with `git` and `make`, or reuses an existing install,
  and loads it from `~/.bashrc` with a block at the top and one at the end.

## [1.2.6] - 2026-12-16

### Added

- Every pane has a header with the program or folder it shows and a close
  button. Drag the header onto the side of another pane to move the pane there,
  or onto the middle to swap the two.
- The pointer becomes an open hand over a pane header or a tab, and a closed one
  while one is being dragged.

### Changed

- Panes that share a row of splits get equal space: three side by side take a
  third of the width each.
- The active pane no longer has a border and the dividers next to it are no
  longer accented; the active pane is the sharp one.

## [1.2.5] - 2026-12-16

### Added

- `Ctrl+Shift+R` (`Cmd+Shift+R` on macOS) turns the split that holds the focused
  pane from side by side to stacked, or back (`toggle-split` in `[keys]`).

### Changed

- Every pane now has the same margin around its text: one column on each side
  and half a row above and below. The window itself no longer adds its own
  margin, so a single pane and a split one look alike.

## [1.2.4] - 2026-12-15

### Added

- Shift+Enter now sends Escape followed by Return (like Alt+Enter), so programs
  that accept multi-line input can insert a line break instead of submitting.

## [1.2.3] - 2026-12-15

### Changed

- The tab bullet is easier to see: the active tab shows a larger solid dot in
  the accent color, while the others keep the small dim bullet.

## [1.2.2] - 2026-12-15

### Fixed

- Copying a selection no longer inserts a line break where a long line wrapped
  at the edge (or was split by a resize): the text is copied as it was
  written. Lines that ended with Enter are still separated.

## [1.2.1] - 2026-12-15

### Fixed

- Resizing the window no longer cuts the text for good. Lines that wrapped at
  the edge are joined and split again for the new width, history included, so
  narrowing the window and widening it back restores the original lines. The
  cursor stays on its text, and a selection is cleared because its lines move.

## [1.2.0] - 2026-12-15

### Added

- The scroll bar can be dragged: press on the strip at a pane's right edge
  and move the pointer. The bar shows while the pointer rests over it.
- Tabs can be reordered by dragging them along the bar; the dragged tab is
  drawn lifted.
- Dragging a text selection above or below its pane scrolls the history, the
  faster the further out the pointer is.

### Changed

- Tabs show a bullet instead of their number; it is bold on the active tab.
  `Alt+1` ... `Alt+9` still go to the tab at that position.

## [1.1.4] - 2026-12-13

### Fixed

- Moving the window to a screen with a different scale factor (for example
  from a Retina display to a standard one) no longer stretches the text
  vertically: the cell size is recomputed for the new scale and the panes are
  laid out again.

## [1.1.3] - 2026-12-11

### Fixed

- On Linux systems that draw through OpenGL (EGL), the window no longer waits
  for the compositor's frame callback when presenting, which stalled the
  event loop while the window was on another workspace. Shells started in
  myTerm do not inherit this setting.

## [1.1.2] - 2026-12-10

### Fixed

- Switching to another workspace no longer makes the desktop report myTerm as
  not responding: the window no longer waits for the compositor when drawing.

## [1.1.1] - 2026-12-09

### Fixed

- Dead keys and compose sequences (`~`, `"`, accents) are typed with the same
  keys as in other applications: myTerm now takes composed text from the
  system's input method.
- The Opacity setting is hidden on systems that cannot draw a see-through
  window, where it had no effect.

## [1.1.0] - 2026-12-09

### Added

- A scroll bar appears at the right edge of a pane when the mouse wheel scrolls
  its history, and hides again a moment after the wheel stops.

## [1.0.1] - 2026-12-08

### Fixed

- Background colors set by programs are drawn (they were ignored). Programs such
  as Claude Code and opencode mark their own mouse selection with a background
  color, so dragging now shows. The same goes for status bars, diffs and
  highlighted lines. A screen with many filled areas is no longer cut off after
  128 rectangles, and reverse video swaps the text and background colors.

### Changed

- The **Font** setting is a list of the monospace fonts installed on the system
  (with the system monospace first) instead of a text box. Click it to open the
  list, then click a font or use the arrows and Enter; Esc goes back.

## [1.0.0] - 2026-12-08

### Changed

- Settings open in a window of their own beside the terminal, with a sidebar of
  pages and clickable controls (Terminal, Text, Colors, Cursor, Window, Keys,
  Shell themes, Updates, About), instead of an in-terminal screen driven with
  Enter. Every change is saved at once; pages longer than the window scroll
  with the wheel, and the keyboard keeps the selected row in view.
- The font rows moved from Terminal to the new Text page.

### Added

- **Colors** page: a live preview of terminal output, seven presets (Default,
  Dracula, Nord, Tokyo Night, Gruvbox Dark, Solarized Dark, Light) and the
  text, background, cursor and selection colors, typed as `#rrggbb`. Changes
  reach the terminal at once and are saved to `[theme]`.
- **Text** page: font, size and bold, plus **line height** (`font.line_height`)
  and **ligatures** (`font.ligatures`), which apply at once.
- **Cursor** page (`[cursor]`): a block, a bar or an underline, and optional
  blinking, which stays on while you type.
- **Opacity** (`window.opacity`, 30 to 100 percent) makes the window background
  see-through while the text stays solid. It needs a compositor with
  transparency support; the page says when there is none.
- **Scrollback** (Terminal page) and a **Window** page: title, which changes at
  once, and the width and height the window opens with.
- **Keys** page: click a shortcut and press the new keys. A chord another
  command already uses is refused, `Backspace` removes a shortcut, and
  **Reset all** restores the defaults. Changes work at once and are saved to
  `[keys]`.

## [0.9.0] - 2026-12-08

### Changed

- The mouse selection is shaded the same way over any text: one fill and one
  text color, instead of each cell's own color turned into a block.

### Added

- `selection_background` and `selection_foreground` in `[theme]` set the
  selection colors. An empty `selection_foreground` picks black or white for
  contrast.

## [0.8.0] - 2026-12-08

### Added

- Every tab has a `×` at its right end: click it to close the tab and all its
  panes.

### Fixed

- Selecting with the mouse no longer shades the blank space after the end of a
  line, nor empty lines; spaces between characters stay selected.

## [0.7.1] - 2026-12-08

### Fixed

- Selected text is now shaded: dragging with the mouse (or `Ctrl+Shift+C` to
  copy) shows the selection. Programs' reverse video is drawn too.

### Changed

- The frame around the active pane is a single line as thick as the lines
  between panes.

## [0.7.0] - 2026-12-08

### Added

- Type in every pane of the active tab at once: `Ctrl+Shift+I` (`Cmd+Shift+I`
  on macOS) toggles it. All panes show the active frame and cursor meanwhile,
  and it turns off when you change tabs.
- Shortcuts can be changed in a `[keys]` table of `config.toml`, by command
  name, and `myterm --shortcuts` prints every shortcut in effect and any
  problem with the table (exit status 1 when there is one). The help screen and
  the welcome screen show the shortcuts in effect.

### Changed

- The set-up menu moved from `Ctrl+Shift+I` to `Ctrl+Shift+O`.

### Fixed

- The frame around the active pane now reaches the window edge on the left and
  at the bottom, as it already did on the right.

## [0.6.0] - 2026-12-08

### Added

- Command-line arguments: `-e <command> [args...]` runs a command in the first
  tab instead of the shell, `--working-directory <dir>` sets where it starts,
  and `--help` / `--version` do what they say. An option myTerm does not know is
  an error (exit status 2) instead of being ignored.
- On Linux, myTerm can be made the default terminal: a "Default terminal" row in
  Settings and a `D` choice on the welcome screen. It puts `myterm.desktop`
  first in `xdg-terminals.list` (the preference list of `xdg-terminal-exec`),
  keeping the other entries and any per-desktop list, and turning it off gives
  the choice back to the next terminal.

### Changed

- The lines between panes are drawn as solid rectangles instead of text, so they
  are continuous, with no gaps between rows.
- With several panes, the active one has the darker background and the others
  keep the window's lighter one with dimmed text, so the focus reads at a glance.

## [0.5.2] - 2026-12-08

### Changed

- A tab scrolls a long folder once, when it gets the focus; after that it keeps
  the last part of the folder it is in.
- Every tab has the same width, whatever its label.
- The settings cog is drawn twice as large.

## [0.5.1] - 2026-12-08

### Added

- A cog at the left end of the tab bar opens the settings screen, which also
  has the About section with the version and the update check.

### Changed

- A tab shows the program running in it (for example `opencode` or `claude`),
  or else the folder it is in. An unselected tab shortens a long folder to
  `.../last-folder`; the selected tab shows the whole path and scrolls it when
  it does not fit. The title a program sets is no longer used for the tab.

## [0.5.0] - 2026-12-08

### Added

- A settings screen (`Ctrl+,`, `Cmd+,` on macOS) to change the font, font size,
  bold text, shell, the oh-my-zsh, oh-my-bash and oh-my-posh themes and the
  startup update check, with a button to check for updates and an About section.
  It works with the keyboard or by clicking a row, and saves every change at
  once, keeping the comments in `config.toml`.
- `font.bold` and `shell_integration.oh_my_bash_theme` (exported as
  `OSH_THEME`) in `config.toml`.

## [0.4.6] - 2026-12-08

### Changed

- myTerm looks for an update at every start, at most once every 10 minutes,
  instead of once a day.

## [0.4.5] - 2026-12-07

### Changed

- The update screen asks "Update now?" and accepts `Y` or `Enter` for yes and
  `N` or `Esc` for no; `S` still skips the version.

## [0.4.4] - 2026-12-07

### Added

- A tab shows what its terminal reports: the title a program sets (OSC 0/2),
  else the working directory (OSC 7, or the shell's directory on Linux), else
  the shell's name.

### Changed

- Tabs are twice as wide, as in a browser or opencode, and labels can be longer.
- The focused pane has a thicker outline with a soft band inside it, and the
  other panes are much darker and dimmer.

## [0.4.3] - 2026-12-07

### Changed

- The tab bar is twice as tall, with wider tabs; the label is centered in it.
- With split panes, the focused pane has a blue outline and the others have a
  darker background and dimmer text.

## [0.4.2] - 2026-12-07

### Added

- The active tab has a solid background, drawn by a small rectangle pipeline
  under the text.

## [0.4.1] - 2026-12-07

### Changed

- The tab bar is always visible, even with a single tab, and ends with a `+`
  button that opens a new tab.
- The window keeps a margin of two columns on each side of the terminal. The
  pointer position, the grid size and the drawing all account for it.

### Fixed

- Clippy no longer fails on Windows for an import used only by a Unix test.

## [0.4.0] - 2026-12-07

### Added

- Mouse support: drag to select text (double click a word, triple click a line)
  and copy/paste with `Ctrl+Shift+C` / `Ctrl+Shift+V` (`Cmd+C` / `Cmd+V` on macOS);
  the wheel scrolls back through the history; click a tab or a pane to select
  or focus it and drag a divider to resize panes; programs that ask for mouse
  reporting (modes 1000, 1002, 1003 and 1006) receive clicks, drags and the
  wheel, and `Shift` selects text anyway. Adds the `arboard` dependency for the
  system clipboard.
- Full-screen programs: the alternate screen (modes 47, 1047, 1049), scroll
  regions (DECSTBM), bracketed paste, application cursor keys and cursor
  visibility. The wheel sends arrow keys on the alternate screen when the
  program did not ask for the mouse. Checked by running `less`, `nvim` and
  `tmux` in a PTY through the parser.

## [0.3.0] - 2026-12-07

### Added

- Help screen (`F1` or `Ctrl+Shift+H`): where `config.toml` lives and every
  shortcut for the current platform.
- The interactive installer now guides a first install through the shell: it
  detects the OS and offers only what fits, asks which shell to use, whether to
  make it the login shell, whether to install a prompt framework (oh-my-bash,
  oh-my-zsh, oh-my-posh), whether to carry the aliases and exports of `~/.bashrc`
  over to `~/.zshrc` when switching to zsh, and whether to back up the shell
  files under a name you choose. A summary comes last and nothing runs until it
  is confirmed; every step can go back or be skipped, and skipping keeps the
  existing configuration. Updates, `--yes`, `--dry-run` and `--uninstall` are
  unchanged.

## [0.2.0] - 2026-12-06

### Added

- In-place updates: a background check (at most daily) against the project's
  GitHub releases shows an update screen with the release notes and the choices
  Update now, Skip this version and Later; updating asks to close myTerm, then
  the verified installer (SHA-256) replaces the files and starts myTerm again.
  `Ctrl+Shift+U` checks on demand; `[update] check = false` or
  `MYTERM_NO_UPDATE_CHECK=1` turns the background check off. The installer gained
  `--after-exit` and `--launch` for this hand-over.
- Tabs and split panes with keyboard shortcuts (Cmd on macOS, Ctrl+Shift
  elsewhere): new and close tab, next and previous tab, tab by number, split
  side by side or stacked, move focus and resize between panes. The tab bar
  shows only with more than one tab. The shell picker now applies to the
  focused pane.
- `myterm-installer`: a self-contained TUI installer that embeds myTerm and its
  icon (Linux `~/.local`, macOS `.app` bundle, Windows with a Start Menu
  shortcut), with `--yes`, `--dry-run`, `--uninstall` and `--prefix`, backups of
  files it would replace, and uninstall.
- `install.sh` one-line installer with SHA-256 verification, a release workflow
  that builds the installers on tag push, and a Homebrew formula template.
- CI builds the installer and smoke-tests it on Linux, macOS and Windows.
- Application icon (neon `>_` prompt), embedded in the window and the Windows
  executable, with a Linux launcher entry and an install/uninstall script.
- Workspace with `myterm-core` (pure library) and `myterm` (GUI binary).
- Incremental VT/ANSI parser: CSI, SGR (16/256/truecolor), cursor movement,
  erase, insert/delete, scroll, UTF-8, sequences split across reads.
- Screen grid with cursor, bounded scrollback and resize.
- PTY session (Unix PTY / Windows ConPTY) with a background reader thread.
- GPU renderer: `winit` window, `wgpu` surface, `glyphon` text and block cursor.
- Keyboard input translation, including Ctrl/Cmd letter sequences.
- TOML configuration (shell, scrollback, font, window, theme) with defaults.
- Project docs: README, ARCHITECTURE, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY.
- GitHub Actions CI on Linux, Windows and macOS (build, test, fmt, clippy).
- Issue and pull request templates.
- OS-aware set-up menu (`Ctrl+Shift+I`): bash + oh-my-bash, zsh + oh-my-zsh,
  oh-my-posh and PowerShell + oh-my-posh per platform, with prerequisite steps,
  the exact official commands and warnings shown before anything is typed into
  the terminal.
- First-run welcome screen (shown only when no `config.toml` exists) with
  shortcuts to the shell picker and the set-up menu.
- Shell picker overlay (`Ctrl+Shift+S`) to switch the running shell; the choice
  is saved to `config.toml` without rewriting other keys or comments.

### Changed

- `font.family` now defaults to `JetBrainsMono Nerd Font` and is actually applied;
  missing fonts fall back to other Nerd Fonts, then the system monospace font.

### Fixed

- Saving a shell name containing control characters no longer corrupts
  `config.toml`.
- CI token is read-only.
- A lost or outdated GPU surface is now reconfigured and redrawn instead of
  leaving the window blank.
- Private CSI sequences, truncated UTF-8 and unterminated OSC strings no longer
  corrupt the output that follows; resizing smaller keeps the prompt visible.
- Ctrl/Shift/Alt arrows, Home/End/Insert/Delete/PageUp/PageDown, F1-F12 and
  Shift+Tab are sent to the shell; AltGr characters are typed as text.
- Minimum supported Rust version corrected to 1.89.
- Window never appeared: frames are now presented with `queue.present`.
- GL fallback on GPUs without usable Vulkan (display handle passed to wgpu).
- Background rendered too light on sRGB surfaces (clear color is now linear).

## [0.1.0] - TBD

Initial public release.
