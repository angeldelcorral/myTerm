# Feature: guided shell setup in the installer

Objective: the installer detects the OS and walks the user through choosing a shell, optionally installing oh-my-XX, with backups and a final summary, before anything runs.
Branch: `feat/installer-wizard` (created) · Delivery: `ask-on-risk` (no push or release without the user's say-so) · Test runner: `cargo test --workspace`.

## Specs

- **S1 — Request.** "deberia detectar el sistema operativo, y solo mostrar las opciones correspondientes, es decir, llevar al usuario a elegir, 1ero, que shell, que seleccione una shell, luego perguntar si desea instalar oh-my-XX, y al final un resumen con lo seleecionado para iniciar el proceso de instalacion"
- **S2 — Backup.** "debe existir la posibilidad de crearun backup de la shell que ya se tiene instalada, indicando el nombre del backup"
- **S3 — Migration.** "podrias migrar el .bashrc a .zshrc despues que se instale si se elige cambiar de shell en el sistema operativo, si no se elige y se salta deberia tomar la configuracion que ya se tenia"
- **S4 — Navigation (assumption, from the user's earlier complaint).** Every wizard step can go back (`Esc`) and skip; nothing runs until the summary is confirmed.
- **S5 — Existing behavior (assumption).** The plain text flow (`--yes`, `--dry-run`, no terminal), `--uninstall` and the update flow (`--after-exit`, `--launch`) behave as before.

## Tasks

- [x] T1 — wizard model: steps shell → oh-my-XX → backup → summary, per-OS options (S1, S4)
- [x] T2 — backup of shell config with a user-chosen name (S2)
- [x] T3 — .bashrc → .zshrc migration when the shell changes (S3)
- [x] T4 — apply the confirmed plan after the files are installed (S1, S5)

## Evidence

- `cargo test --workspace` and `cargo clippy --workspace --all-targets` clean. Live check in a pty with a temporary `HOME`: menu → shell → login shell → framework steps shown, nothing written. Frameworks were never installed for real.
- Unverified: Windows command execution (`powershell -NoProfile -Command`), `chsh`, a real oh-my-zsh install.
- Migration, as agreed: only top-level `alias`/`export` lines, never PS1/PROMPT_COMMAND/HISTCONTROL/OSH; `~/.bashrc` untouched; a marker makes a repeat a no-op.

## Log

- L1 (2026-12-07) — "el instalador, que es de línea de comandos, no tiene como regresar como seleccionar  hacer skip, lo instale en omarchy y solo inicio la instalacion sin mas" / "si mostro la seleccion, pero no me ofrecio elegir la shell ni si queria instalar oh-my-XX"
- L2 (2026-12-07) — Design choice from the user: the steps live in the installer (not "open myTerm at the end").
- Evidence: the installer already has a TUI menu (Install/Quit → confirm → result) in `crates/installer/src/tui.rs`; shell/oh-my-XX logic exists only in `crates/core/src/setup.rs` (`items`, `Plan`, `Step`) and the installer does not depend on `myterm-core`.
