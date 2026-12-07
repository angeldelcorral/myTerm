# Feature: mouse support in the terminal

Objective: selecting and copying text, wheel scrollback, click on tabs and panes, and mouse reporting to programs (vim, tmux, htop).
Branch: `feat/mouse` · Delivery: `ask-on-risk` (no push, tag or release without the user's say-so) · Test runner: `cargo test --workspace`.

## Specs

- **S1 — Request.** "agregarle la funcionalidad de mouse en la terminal". Chosen scope: "Seleccionar y copiar texto, Rueda: scrollback, Clic en pestañas y paneles, Mouse para programas (vim, tmux, htop)".
- **S2 — Select and copy.** Drag selects (double click a word, triple click a line); copy to the clipboard and paste. Shortcuts: `Ctrl+Shift+C` / `Ctrl+Shift+V`, `Cmd+C` / `Cmd+V` on macOS (assumption). A selection shows highlighted and goes away when the user types.
- **S3 — Wheel.** The wheel walks the scrollback (3 lines per notch, assumption); typing or new input at the bottom returns to the live screen. Over a program that asked for the mouse, the wheel goes to the program instead.
- **S4 — Tabs and panes.** A click on a tab selects it; a click in a pane focuses it; dragging a divider resizes the panes next to it.
- **S5 — Programs.** When a program asks for the mouse (`CSI ? 1000/1002/1003 h`, `CSI ? 1006 h`), clicks, drag and wheel are reported to it in the encoding it asked for (SGR, or legacy X10 when 1006 is off). Holding Shift selects text instead (the xterm convention).
- **S6 — Existing behavior (assumption).** Keyboard input, shortcuts, overlays (welcome, help, picker, setup, update) and rendering are unchanged; while an overlay is open the mouse does nothing.
- **Known gaps (not requested):** the VT parser had no alternate screen, scroll regions or other private modes before this feature; wheel-as-arrows in an alternate screen and bracketed paste are therefore not part of it.

## Tasks

- [x] T1 — core: mouse modes in the VT parser + report encoding (S5)
- [x] T2 — core: scrolled view of the grid, selection and its text (S2, S3)
- [x] T3 — app: clipboard (new dependency), copy/paste shortcuts, per-pane view state (S2, S3) — Risk: item 5 (dependency)
- [x] T4 — app: mouse events: tabs, panes, dividers, wheel, selection, reporting (S2-S5)
- [x] T5 — docs and live check (S6)

## Evidence

- `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` clean. Commits: T1 `6efdb87`, T2 `20e7afd`, T3 `7107d6c` (dependency, own commit), T4/T5 next.
- Live: smoke start only (isolated config, killed by pid, no errors). **No mouse event was exercised live**: no click injector exists on this machine (`ydotool`/`wlrctl` absent, `/dev/uinput` root-only) and moving the user's real cursor was not authorized. The window glue in `crates/app/src/mouse.rs` has no automated test; everything it decides is in tested pure code (`pointer.rs`, `core::mouse`, `core::selection`, `core::view`, `Layout::drag_divider`, `chrome::tab_spans`).
- Dependency: `arboard 3.7` with `default-features = false, features = ["wayland-data-control"]`; 12 new crates in `Cargo.lock` (arboard, clipboard-win, error-code, fixedbitset, foldhash, hashbrown, nom, objc2-app-kit, os_pipe, petgraph, tree_magic_mini, wl-clipboard-rs). Not built on macOS or Windows here (CI does).
- Risk: T3 item 5 (dependency); T4 none beyond the above.

- Independent verifier (sonnet, read-only): S1-S3, S5, S6 PASS by code; S4 FAIL: a divider drag never ended (`on_release` handed `Grab::Divider` back). Fixed with `after_release` (pure, tested) and by clearing the grab when an overlay swallows a release; added a core test for `?1006l`. Its claim that X11 was missing was wrong: `cargo tree` shows `arboard` with both `x11rb` and `wl-clipboard-rs`. Licenses of clipboard-win, error-code and objc2-app-kit were not checked (not in the local registry).

## Log

- L1 (2026-12-07) — "no, trabajemos en agregarle la funcionalidad de mouse en la terminal"
- L2 (2026-12-07) — Scope answer: "Seleccionar y copiar texto, Rueda: scrollback, Clic en pestañas y paneles, Mouse para programas (vim, tmux, htop)".
- Route: all tasks inline (units depend on each other: no Writer trigger).
- Evidence: no mouse code existed (`grep` for mouse/wheel/clipboard found none); `vt.rs` ignores `h`/`l` and every private sequence; the grid has scrollback but the renderer draws only the visible screen.
