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

## Configuration

myTerm reads `$XDG_CONFIG_HOME/myterm/config.toml`, falling back to
`~/.config/myterm/config.toml`. A fully commented example lives in
[`docs/config.example.toml`](docs/config.example.toml).

```toml
shell = "/bin/zsh"          # optional; falls back to $SHELL, then /bin/sh
shell_args = ["-l"]
scrollback = 10000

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

If the file is missing or invalid, myTerm starts with built-in defaults.

## What works today

- Incremental VT/ANSI parser: CSI, SGR (16/256/truecolor), cursor movement,
  erase, insert/delete, scroll, UTF-8, sequences split across reads.
- Screen grid with cursor, scrollback and resize.
- Real PTY session (Unix PTY / Windows ConPTY) with keyboard input.
- Block cursor, GPU text rendering, configurable theme and font size.
- TOML configuration with defaults.

## Roadmap

Planned, not yet implemented:

- Alternate screen, mouse reporting and bracketed paste.
- Text selection, copy/paste and scrollback navigation.
- Tabs and split panes.
- **Shell selection and onboarding.** Pick or switch the login shell (bash,
  zsh, fish, PowerShell) from the UI or config, detect installed shells and
  remember the choice per profile.
- **zsh + oh-my-zsh on Linux and macOS.** Detect zsh, offer to make it myTerm's
  shell, guide the oh-my-zsh install, and change the active theme from myTerm's
  config. Themes are driven by per-profile environment variables (for example
  `ZSH_THEME`), documented so `~/.zshrc` does not hardcode the value.
- **Windows shell integrations.** oh-my-posh profiles for PowerShell; oh-my-zsh
  only inside WSL or MSYS2, because oh-my-zsh is zsh-only and zsh does not run
  natively on Windows. The same profile and theme configuration applies.
- **Per-profile environment variables.** A config `env` map so shell
  integrations and themes can be set without hand-editing dotfiles.
- Font ligatures and font fallback chains.
- Ligature-aware shaping tuning and HiDPI polish.
- Windows and macOS release packaging.

## Contributing

Contributions are welcome. Please read [`CONTRIBUTING.md`](CONTRIBUTING.md) and
our [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md) first. For security issues use
[`SECURITY.md`](SECURITY.md), never a public issue.

## License

MIT. See [`LICENSE`](LICENSE).
