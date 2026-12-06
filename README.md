# myTerm

A fast, native, cross-platform terminal emulator written in Rust.

myTerm is a from-scratch, MIT-licensed terminal focused on one thing: a small,
predictable, GPU-accelerated core that starts instantly and stays out of your
way. It is inspired by the ergonomics of iTerm2 but shares no code with it.

> **Status: early development (0.1.0).** The emulation core, PTY bridge and GPU
> renderer are working and tested. See [Roadmap](#roadmap) for what is not here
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
└── app/    myterm       — winit window, wgpu surface, glyphon text, input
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

## Install with the icon

The icon lives in `assets/icon/` (`myterm.svg` is the master; run
`assets/icon/generate.sh` to rebuild the PNG, `.ico` and `.icns` files).

- **Linux:** `cargo build --release -p myterm`, then
  `packaging/linux/install.sh`. It installs the binary, the launcher entry and
  the icon under `~/.local` (set `PREFIX=/usr/local` and use `sudo` for a
  system-wide install; `--uninstall` removes it). The desktop finds the icon
  through the `myterm` application id.
- **Windows:** the icon is embedded in `myterm.exe` at build time.
- **macOS:** `assets/icon/myterm.icns` is ready for an app bundle; no bundle or
  installer is produced yet.

## Configuration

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
# oh_my_posh_theme = "~/themes/clean.omp.json"

[font]
family = "monospace"
size = 14.0

[window]
width = 1024
height = 640
title = "myTerm"

[theme]
foreground = "#d8dee9"
background = "#1e1e2e"
cursor = "#f5e0dc"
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
- Set-up menu: press `Ctrl+Shift+I`. It detects your OS and current shell and
  offers only what fits: bash + oh-my-bash and zsh + oh-my-zsh on Linux/macOS,
  oh-my-posh (works on every OS) and, on Windows, PowerShell 7 + oh-my-posh
  (oh-my-zsh/oh-my-bash need WSL or MSYS2). Missing prerequisites (zsh, git,
  PowerShell) become a first step using your package manager or winget. It shows
  every exact command, its source and any warning (oh-my-bash replaces
  `~/.bashrc`, keeping a backup), and only after you confirm types them into your
  terminal so they run in plain sight and Ctrl+C stops them. myTerm downloads and
  edits nothing itself.
- Shell picker: press `Ctrl+Shift+S`, choose with Up/Down and Enter (Esc cancels)
  to restart the session with another shell. The choice is saved as `shell` in
  `config.toml` (other keys and comments are preserved), so it applies on the
  next launch too.

## Roadmap

Planned, not yet implemented:

- Alternate screen, mouse reporting and bracketed paste.
- Text selection, copy/paste and scrollback navigation.
- Tabs and split panes.
- **Automatic prompt activation.** After installing oh-my-posh or oh-my-zsh you
  still add the init line to your shell profile yourself; the menu tells you
  which one.
- Font ligatures and font fallback chains.
- Ligature-aware shaping tuning and HiDPI polish.
- Windows and macOS release packaging.

## Contributing

Contributions are welcome. Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) and
our [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) first. For security issues use
[`SECURITY.md`](SECURITY.md), never a public issue.

## License

MIT. See [`LICENSE`](LICENSE).
