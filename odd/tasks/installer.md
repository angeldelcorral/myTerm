# Feature: myTerm installer — a single self-contained TUI installer, in the style of Gentleman.Dots

Objective: one installer binary per platform that carries myTerm inside and leaves it installed with its icon.
Branch: `feat/installer` · Delivery: `ask-on-risk` (no push, tag or release without the user's say-so) · Test runner: `cargo test --workspace`.

## Specs

- **S1 — Request.** "puedes hacer un instalador como el de gentleman dots, mira como esta construido el instalador aqui: https://github.com/Gentleman-Programming/Gentleman.Dots". Earlier: "cuando se compile y se cree el instalador debe terminar instlando la app con ese icono".
- **S2 — Embedded payload (user decision).** "llevalo dentro": the installer contains the myTerm binary and the icon assets; it needs no network at install time.
- **S3 — Shape, mirroring the reference.** A TUI installer (reference: Go + Bubble Tea) that detects the OS, shows what it will install and where, installs, and reports. It also has a non-interactive mode for scripts and CI, and an uninstall. Reference ships one binary per OS/arch as GitHub release assets, plus a Homebrew tap and a `curl` one-liner.
- **S4 — Per-OS result.** Linux: binary, icons (hicolor sizes + scalable), `.desktop` entry, under `~/.local` by default. macOS: an `.app` bundle with `Info.plist` and the `.icns`. Windows: binary under `%LOCALAPPDATA%\Programs`, a Start Menu shortcut carrying the icon. Windows and macOS cannot be exercised on this Linux machine; CI runs them.
- **S5 — Safety.** Never overwrite foreign files silently: back up what exists before replacing it. Uninstall removes only what the installer put there. Tests and live checks use a temporary prefix, never the real home (see the safe-verification memory).
- **S6 — Not in scope unless asked.** Publishing a release, pushing a tag, creating the Homebrew tap repository, code signing / notarization.
- **S7 — Assumptions (not user requests).** Rust with `ratatui` + `crossterm` for the TUI; hand-parsed flags (`--yes`, `--dry-run`, `--uninstall`, `--prefix`); the installer is a new workspace crate `myterm-installer`.

## Tasks

- [x] **T1** (S2, S4, S5) Install planner in a pure, testable module: per-OS layout, file operations as data, dry-run, apply with backup, uninstall. Route: inline. Evidence: RED (10 of 14 failing against stubs) then GREEN, 15 tests. Commit: see Log L6.
- [ ] **T2** (S2) Embed the payload: `build.rs` finds the release `myterm` binary and icon assets; a clear runtime error when the payload is absent. Route: inline. Commit: —
- [ ] **T3** (S3, S7) CLI flags and non-interactive mode wired to the planner. Route: inline. Commit: —
- [ ] **T4** (S3) TUI screens: detect/welcome, confirm with the exact plan, progress, done; uninstall flow. Route: inline. Commit: —
- [ ] **T5** (S4) macOS `.app` bundle and Windows shortcut steps. Route: inline. Commit: —
- [ ] **T6** (S3) Release workflow (build per OS, embed, checksums, upload on tag) and Homebrew formula template. Route: inline. Commit: —
- [ ] **T7** Docs: README install section, CHANGELOG, reference to the one-liner. Route: inline. Commit: —

## Log

- **L1 (user, verbatim):** "puedes hacer un instalador como el de gentleman dots, mira como esta construido el instalador aqui: https://github.com/Gentleman-Programming/Gentleman.Dots"
- **L2 (research):** Read via `gh api` (public repo). `installer/` is a Go module (`cmd/gentleman-installer`, `internal/system`, `internal/tui`, `e2e/`). Binaries are cross-compiled with `GOOS`/`GOARCH` and published as `gentleman-installer-<os>-<arch>` release assets; a `homebrew-tap/Formula` is updated by hand per release; the only workflow in the repo is E2E testing (Docker). The TUI offers backup/restore, detection of the OS and existing configs, and CLI flags for CI. It installs other tools (Neovim, zsh, tmux), whereas this installer installs myTerm itself. Windows is WSL only there.
- **L3 (user decision, verbatim):** "llevalo dentro" — answering whether the installer should embed myTerm or download it from the release. Recommended embed: simpler, works offline, no code fetched at install time; cost is a larger installer.
- **L4 (route):** Large task by the resume test (several deliverables across sessions). No writer trigger holds (units are sequential and share the planner), so every task is written inline by the parent, with a commit per work unit.
- **L5 (mirror pending):** Engram mirror `odd/installer/tasks` could not be saved: auto mode could not review `mem_save` because a hook changes the call. The local file is the source; the mirror stays pending and is retried at the next task transition.
- **L6 (T1 done):** `crates/installer/src/plan.rs`: `Os`, `Env`, `Payload`, `Plan`, `FileSpec`, `Outcome`, `plan_install`, `plan_uninstall`, `apply`, `remove`. One `layout()` is the single source of paths for install and uninstall. Replace keeps the old file as `<name>.myterm-backup`, `-2`, ... (never overwritten); identical files are `Unchanged`; writes go through a sibling temp file and rename; `remove` deletes exact paths then `remove_dir` on owned dirs (non-empty ones stay). A payload missing an icon size skips it instead of writing an empty icon. Design fix during the unit: my first layout always listed 8 PNG sizes. RDD is off globally, so no native review. **Risk: item 1 (uninstall deletes files at fixed paths).** Known limitation to address in T3/T4: uninstall removes those paths regardless of content and does not restore backups, so running it on a machine where the user had their own `~/.local/bin/myterm` would delete it. Mitigation planned: always show the exact list and require confirmation (`--yes` for scripts), and consider restoring the oldest backup. Per the verification-timing rule, one independent verifier runs at the end of the feature, not per unit.
