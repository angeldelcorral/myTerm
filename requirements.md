# Development requirements

Everything needed to build, test and continue developing myTerm on Windows,
macOS (Intel and Apple Silicon) and Linux. Versions come from `Cargo.toml`,
`Cargo.lock`, `rust-toolchain.toml` and `.github/workflows/`.

## Language and toolchain

| Item | Version | Source |
|------|---------|--------|
| Language | Rust, edition 2021 | `Cargo.toml` |
| Minimum supported Rust (MSRV) | 1.89 | `workspace.package.rust-version`, CI `msrv` job |
| Toolchain channel | `stable` (last verified: 1.100.1) | `rust-toolchain.toml` |
| Components | `rustfmt`, `clippy` | `rust-toolchain.toml` |
| Cargo resolver | 2 | `Cargo.toml` |
| Project version | 1.1.2 | `workspace.package.version` |
| License | MIT | `Cargo.toml` |

Install Rust with [rustup](https://rustup.rs). The `rust-toolchain.toml` file
selects the right channel and components automatically.

## Workspace crates

| Crate | Binary | Purpose |
|-------|--------|---------|
| `crates/core` | (library) | VT parser, screen grid, PTY, configuration, setup. Default workspace member. |
| `crates/app` | `myterm` | winit window, wgpu surface, glyphon text, input |
| `crates/installer` | `myterm-installer` | Self-contained TUI installer that embeds `myterm` |
| `crates/update` | (library) | Release lookup, download and hand-over |

## Frameworks and dependencies

Declared requirement, with the version pinned in `Cargo.lock` in parentheses.

| Crate | Declared | Locked | Used by | Role |
|-------|----------|--------|---------|------|
| `wgpu` | 30 | 30.0.2 | app | GPU rendering (Vulkan / Metal / DX12 / OpenGL) |
| `winit` | 0.30.13 | 0.30.13 | app | Windowing and input (X11, Wayland, Win32, AppKit) |
| `glyphon` | 0.12.0 | 0.12.0 | app | GPU text rendering |
| `arboard` | 3.7.0 (`wayland-data-control`, no default features) | 3.7.0 | app | Clipboard |
| `pollster` | 1.0.3 | 1.0.3 | app | Blocking on async wgpu calls |
| `winresource` | 0.1 (Windows only, build-dep) | 0.1.34 | app | Embeds the `.ico` into `myterm.exe` |
| `portable-pty` | 0.9.0 | 0.9.0 | core | Cross-platform PTY (ConPTY on Windows) |
| `serde` | 1.0.229 (`derive`) | 1.0.229 | core | Serialization |
| `toml` | 1.0.7 | 1.2.3 | core | Config parsing |
| `thiserror` | 2.0.21 | 2.0.21 | core | Error types |
| `ratatui` | 0.30 | 0.30.2 | installer | TUI installer |
| `ureq` | 3 (`rustls`, no default features) | 3.6.0 | update | HTTPS client, no OpenSSL needed |
| `serde_json` | 1 | 1.0.156 | update | Release metadata |
| `sha2` | 0.10 | 0.10.9 | update | Checksum verification |

Always build with `Cargo.lock` committed; use `cargo build --locked` to
reproduce the exact dependency set.

## Supported platforms and targets

| Platform | Rust target | CI runner | Notes |
|----------|-------------|-----------|-------|
| Linux x86_64 | `x86_64-unknown-linux-gnu` | `ubuntu-latest` | Tested and released |
| Windows x86_64 | `x86_64-pc-windows-msvc` | `windows-latest` | Tested and released |
| macOS Intel | `x86_64-apple-darwin` | `macos-15-intel` | Tested and released |
| macOS Apple Silicon | `aarch64-apple-darwin` | `macos-15-intel` (cross-compiled) | Released, not run in CI |

Add the Apple Silicon target on an Intel Mac (or the reverse) with:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
```

## Per-platform prerequisites

### All platforms

- `git`
- A GPU with Vulkan, Metal, DX12 or OpenGL support (needed to run the GUI;
  the `core` crate builds and tests headlessly)
- A desktop display session to run `myterm` itself

### Linux

- A C toolchain / linker (`gcc` or `clang`, `build-essential` on Debian/Ubuntu)
- `pkg-config`
- Vulkan or OpenGL drivers (Mesa, or the vendor driver)
- X11 or Wayland session (winit supports both; clipboard uses
  `wayland-data-control` on Wayland)
- Optional, for the setup feature: `zsh`, `bash`, `curl`, `git`

```sh
# Arch
sudo pacman -S base-devel pkgconf vulkan-icd-loader
# Debian / Ubuntu
sudo apt install build-essential pkg-config libvulkan1 mesa-vulkan-drivers
# Fedora
sudo dnf install gcc pkgconf-pkg-config vulkan-loader mesa-vulkan-drivers
```

Package names are indicative; the repository does not pin them in CI.

### Windows

- Windows 10 or later (ConPTY is required by `portable-pty`)
- Visual Studio Build Tools with the **Desktop development with C++** workload
  (MSVC linker and Windows SDK) for the `x86_64-pc-windows-msvc` target
- Rust installed through `rustup-init.exe` with the MSVC host toolchain
- Git for Windows (its Git Bash is needed to run `packaging/build.sh`)
- PowerShell is the default shell; `oh-my-zsh` / `oh-my-bash` need WSL or MSYS2

### macOS (Intel and Apple Silicon)

- Xcode Command Line Tools: `xcode-select --install`
- Metal-capable GPU (any supported Mac)
- Homebrew, required by the setup feature to install `oh-my-posh`
  (<https://brew.sh>)
- Rust targets for both architectures if you build the universal pair of
  installers (see above)

## Build, test and lint

Commands are identical on every platform.

```sh
cargo build --release -p myterm        # GUI binary
cargo test --workspace                 # tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
cargo check --workspace --all-targets  # MSRV check with Rust 1.89
```

CI runs with `RUSTFLAGS=-D warnings`, so warnings fail the build.

### Installer

Build `myterm` first, then the installer that embeds it. Never build both in a
single `cargo build` invocation: the installer could embed a stale binary.
Use the helper script (run it from Git Bash on Windows):

```sh
packaging/build.sh                              # host platform
packaging/build.sh --target aarch64-apple-darwin
packaging/ci/smoke.sh <installer> <myterm>      # smoke test
```

### Linux desktop integration (optional)

```sh
packaging/linux/install.sh              # installs under ~/.local
packaging/linux/install.sh --uninstall
```

## CI and release

| Item | Value |
|------|-------|
| CI | `.github/workflows/ci.yml`: fmt, clippy, tests and installer smoke test on Linux, Windows and macOS Intel; MSRV job on Linux |
| Release | `.github/workflows/release.yml`, triggered by pushing a `v*` tag; builds one installer per platform and publishes a GitHub release with SHA-256 checksums |
| Rust in CI | `dtolnay/rust-toolchain@stable` (MSRV job: `@1.89`) |
| Actions used | `actions/checkout@v4`, `Swatinem/rust-cache@v2`, `actions/upload-artifact@v4`, `actions/download-artifact@v4` |

Release assets: `myterm-installer-linux-x86_64`,
`myterm-installer-macos-x86_64`, `myterm-installer-macos-arm64`,
`myterm-installer-windows-x86_64.exe`.

## Quick start on a new machine

```sh
rustup toolchain install stable
rustup component add rustfmt clippy
git clone https://github.com/angeldelcorral/myTerm
cd myTerm
cargo test --workspace
cargo build --release -p myterm
```
