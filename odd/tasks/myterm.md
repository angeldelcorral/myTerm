# Feature: myTerm — a fast, native, cross-platform terminal emulator

Objective: ship an MIT-licensed Rust terminal emulator (iTerm2 alternative) for Linux, Windows and macOS.
Branch: `feat/bootstrap` · Delivery: `ask-on-risk` · Test runner: `cargo test --workspace` (core is headless-testable).

## Specs

- **S1 — Cross-platform.** The emulator must build and run on Linux, Windows and macOS. Rust with `winit` + `wgpu` + `portable-pty` gives one codebase for all three; PTY uses Unix PTY and Windows ConPTY via `portable-pty`.
- **S2 — License.** MIT. The project ships a `LICENSE` file (MIT). Implementation is clean-room; no GPL (iTerm2) source is copied, because a GPL fork cannot be relicensed MIT.
- **S3 — Language.** Rust ("el lenguaje mas veloz y ligero"). Performance-critical core is a pure library crate `myterm-core`; the GPU/app layer is a separate binary crate `myterm`.
- **S4 — Name and identity.** The project is named **myTerm**; binary `myterm`; config directory `myterm`.
- **S5 — Start the whole project.** "inicia todo el proyecto, no hay carpeta ni repositorio en github". Workspace scaffolding, core emulation, app frontend, docs and CI must exist from the start.
- **S6 — No remote without permission.** Do not create or push a GitHub remote without explicit permission. Local git history only.
- **S7 — Professional open-source quality.** README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, CHANGELOG, ARCHITECTURE, license, CI on 3 OSes, issue/PR templates, formatting and lint gates.
- **S8 — Shell integration and themes.** Let the user add or switch shells (zsh included) and manage oh-my-zsh (Linux/macOS) and oh-my-posh (Windows) themes from configuration, through per-profile environment variables such as `ZSH_THEME`. oh-my-zsh is zsh-only; on Windows it runs only inside WSL/MSYS2, so native Windows uses oh-my-posh.

## Tasks

| ID | Specs | Route | Status | Evidence |
|----|-------|-------|--------|----------|
| T1 | S3,S5 | inline | done | Workspace `Cargo.toml`, `rust-toolchain.toml`, `.gitignore`, `.editorconfig`, MIT `LICENSE`, `crates/core`, `crates/app` |
| T2 | S3,S7 | inline | done | Core: `cell.rs`, `grid.rs`, `vt.rs`, `pty.rs`, `config.rs`; 17/17 tests pass |
| T3 | S1,S3 | inline | done | App: `renderer.rs` (wgpu 30 + glyphon 0.12), `terminal.rs` (PTY thread → VT parser), `main.rs` (winit 0.30); builds clean, clippy `-D warnings` clean |
| T4 | S7 | inline | done | README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, CHANGELOG, ARCHITECTURE, CI (3 OS), issue/PR templates, `docs/config.example.toml` (+ parse test) |
| T5 | S6 | done | `git init -b feat/bootstrap`; 3 commits (`d80c4c1`, `e4cd10a`, `9772831`); no remote |
| T6 | S1,S7 | inline | done (Linux/Wayland) | Release build OK. Root cause of `gl not compatible with provided surface`: `Instance::default()` carried no display handle; fixed with `InstanceDescriptor::new_with_display_handle(event_loop.owned_display_handle())` plus a `force_fallback_adapter` retry. Verified: app runs 8s without error on Haswell (backend Gl, Mesa Iris Pro P5200); fmt, clippy `-D warnings`, 23 tests clean. Windows/macOS unverified. |
| T7 | S8 | inline | done | README roadmap and S8 record shell/theme integration scope; implementation pending |
| T8 | S8 | inline | done | Config `env` map + `[shell_integration]` (`zsh_theme`→`ZSH_THEME`, `oh_my_posh_theme`→`POSH_THEME`), `shell_env()` precedence, `available_shells()` PATH scan; PTY applies env; 23 tests |
| T9 | S8 | inline | partial | Shell picker done: core `picker.rs` (6 tests), `Ctrl+Shift+S` overlay, session switch with per-session ids so the replaced shell's exit does not quit the app. Live test via wtype: menu shown, Down+Enter -> `echo $0` printed `sh`, app stayed alive. Choice persisted to config (L13). Not done: first-run onboarding, guided oh-my-zsh/oh-my-posh install. |

## Log

- **L1 (original request, verbatim excerpts):** "inicia todo el proyecto, no hay carpeta ni repositorio en github, el nombre es myTerm." · "MIT o Open Source" · "el lenguaje mas veloz y ligero" · must work on "Linux, Windows, y macOS".
- **L2 (decision):** Rust + `winit` + `wgpu` + `portable-pty` + `glyphon`, own VT parser. Rejected egui/iced/slint/Tauri and GPL iTerm2 fork.
- **L3 (fix):** `glyphon 0.12` depends on `wgpu 30`, not 24 — aligned app `wgpu` to `30`. Committed history must reflect final versions.
- **L4 (fix):** wgpu 30 surface API — `Instance::default()`, `request_adapter → Result`, `request_device(&DeviceDescriptor::default())`, `CurrentSurfaceTexture` enum, frame is presented with `queue.present(frame)` (dropping it presents nothing; corrected in L10), `RenderPassColorAttachment.depth_slice`, `RenderPassDescriptor.multiview_mask`.
- **L5 (verification):** `cargo test --workspace` → 16 passed; `cargo clippy --workspace --all-targets -- -D warnings` → clean; `cargo build -p myterm` → clean.
- **L6 (tracking/commits):** local history on `feat/bootstrap` — `d80c4c1` docs+CI, `e4cd10a` core+app (one commit because splitting core from app would break `cargo build` at bisect; `default-members` only covers core), `9772831` feature plan. No remote created (S6). Working tree clean.
- **L7 (verification):** 17 tests pass (added `shipped_example_config_parses` so `docs/config.example.toml` stays valid); fmt applied; clippy `-D warnings` clean; release binary built. GUI execution pending a desktop display session.
- **L8 (defect + smoke test):** The binary exited 0 when startup failed; now `App.fatal` makes it exit 1, and the adapter error prints an actionable hint. Smoke test on the user's Omarchy/Hyprland host: `DISPLAY=:0` present, Intel Haswell iGPU + NVIDIA GK107, Mesa GL installed, but **no Vulkan ICD** (`/usr/share/vulkan` absent; only `vulkan-icd-loader`). wgpu 30 reports `gl not compatible with provided surface`, so no adapter. Fix: install `vulkan-intel`. GUI execution remains unverified on this host until then.
- **L9 (requirement change, verbatim):** "agrega al bloque de roadmap la posibilidad de agregar o cambiaar a zsh e instalar oh-my-zsh y agregar dentro de la configuracion la posibilidad de manejar las caracteristicas de oh-my-zsh como cambiar de thema etc para lnux y mac y para windows oh-my-posh o si es compatible co nuestro terminal dejar oh-my-zsh". Recorded as S8/T7; roadmap updated. Technical note: oh-my-zsh is zsh-only, so on native Windows the equivalent is oh-my-posh (PowerShell), while oh-my-zsh works under WSL/MSYS2. Theme switching will use per-profile env vars (e.g. `ZSH_THEME`) instead of rewriting `~/.zshrc`.
- **L10 (S8 config-level delivered):** Test-first: RED (missing `shell_env`/`available_shells_in`, 5-arg `spawn`) → GREEN. Added `[env]` map, `[shell_integration]` (`zsh_theme` → `ZSH_THEME`, `oh_my_posh_theme` → `POSH_THEME`), explicit-env precedence, PATH shell detection, and PTY env application. Tests: theme derivation, override, empty values, shell scan with executable bit, and a real `/bin/sh` child asserting `ZSH_THEME` arrives. 23/23 pass; fmt/clippy/build clean. UI picker + guided install tracked as T9.
- **L9 (fix):** GL fallback now works on Haswell/Wayland; the adapter in use is printed with `MYTERM_DEBUG_GPU=1`. Visual rendering was not inspected, only that startup succeeds.
- **L10 (fix):** Window never appeared on Wayland: `drop(frame)` does not present in wgpu 30; now `queue.present(frame)`. Clear color was sent as sRGB to an sRGB surface (`#1e1e2e` rendered ~`#636378`); now converted to linear (`srgb_to_linear`, 2 tests). Verified by `WAYLAND_DEBUG` (attach calls), `hyprctl clients` (window mapped) and a window screenshot (dark background, readable prompt). Keyboard input not yet tested.
- **L11 (T9 picker):** Option A chosen by the user (in-window overlay). Menu is a `Grid` built in core, so the renderer is unchanged. Selection is marked with `>` plus accent color and bold because the renderer paints no cell backgrounds. Switch starts the new session before killing the old one so a spawn failure keeps the current shell. 29 core tests, clippy `-D warnings` clean.
- **L12 (font):** User asked for font size in config and a Nerd Font default on Unix. `font.size` already existed and worked; `font.family` was ignored (renderer hard-coded `Family::Monospace` in 3 places). Now applied via `resolve_font_family` (configured -> Nerd Font fallbacks -> generic monospace), default `JetBrainsMono Nerd Font` on every OS because Nerd Fonts ship the same TTFs for Linux/macOS/Windows (Windows installed name is often `JetBrainsMono NFM`, covered by the fallback list). Verified live: powerline/house/github glyphs render; `size = 24.0` is visibly larger; missing family prints a note and falls back. 4 new tests. Windows font names unverified on a real Windows host.
- **L13 (persist shell):** Picker choice is saved with `Config::save_shell`: edits only the top-level `shell` line (replace or insert before the first table), so comments and other keys survive; atomic write via a sibling temp file; no dependency added (`toml_edit` rejected as overkill for one key). Selecting the running shell is a no-op (`ShellPicker::changed`). Verified live with an isolated `XDG_CONFIG_HOME`: config with a comment and `[font]` became `shell = "sh"` plus the original content; relaunch printed `shell=sh`; Enter on the current shell created no file. 36 core tests, clippy clean. Windows path escaping covered by a unit test only.
