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
- [ ] T2 — core: scrolled view of the grid, selection and its text (S2, S3)
- [ ] T3 — app: clipboard (new dependency), copy/paste shortcuts, per-pane view state (S2, S3) — Risk: item 5 (dependency)
- [ ] T4 — app: mouse events: tabs, panes, dividers, wheel, selection, reporting (S2-S5)
- [ ] T5 — docs and live check (S6)

## Log

- L1 (2026-12-07) — "no, trabajemos en agregarle la funcionalidad de mouse en la terminal"
- L2 (2026-12-07) — Scope answer: "Seleccionar y copiar texto, Rueda: scrollback, Clic en pestañas y paneles, Mouse para programas (vim, tmux, htop)".
- Route: all tasks inline (units depend on each other: no Writer trigger).
- Evidence: no mouse code existed (`grep` for mouse/wheel/clipboard found none); `vt.rs` ignores `h`/`l` and every private sequence; the grid has scrollback but the renderer draws only the visible screen.
