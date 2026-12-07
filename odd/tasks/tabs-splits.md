# Feature: tabs and split panes with keyboard shortcuts

Objective: several terminal sessions in tabs, and several panes inside a tab, all driven from the keyboard.
Branch: `feat/tabs-splits` · Delivery: `ask-on-risk` (no push or PR without the user's say-so) · Test runner: `cargo test --workspace`.

## Specs

- **S1 — Request.** "funciona en macos, ahora haynque agregar las tabs y las divisiones del terminal, con los shortcuts de teclado"
- **S2 — Tabs.** Open a new tab, close it, switch between tabs, all with keyboard shortcuts. Each tab owns its own shell session.
- **S3 — Splits.** Divide the terminal into panes inside a tab, in both directions, move between panes, resize them and close one, all with keyboard shortcuts. Every pane owns its own shell session.
- **S4 — Shortcuts (assumption, not a user request; the user can change it).** macOS uses Cmd, Linux and Windows use Ctrl+Shift, because plain Ctrl combinations belong to the programs running inside the terminal. New tab Ctrl+Shift+T / Cmd+T; close pane (last pane closes the tab) Ctrl+Shift+W / Cmd+W; next tab Ctrl+Tab / Cmd+Shift+]; previous tab Ctrl+Shift+Tab / Cmd+Shift+[; tab N Alt+1..9 / Cmd+1..9; split side by side Ctrl+Shift+D / Cmd+D; split stacked Ctrl+Shift+E / Cmd+Shift+D; focus pane Ctrl+Shift+Arrows / Cmd+Alt+Arrows; resize pane Ctrl+Shift+Alt+Arrows / Cmd+Ctrl+Arrows.
- **S5 — Nothing existing changes.** With one tab and one pane the window looks and behaves as today (no tab bar). Ctrl+Shift+S (shell menu) and Ctrl+Shift+I (install menu) keep working; the shell menu applies to the focused pane. Key encoding for programs inside the terminal is unchanged for every key that is not a shortcut above.
- **S6 — A session that ends closes only its pane.** When a shell exits its pane closes; the last pane closes its tab; the last tab closes the window.
- **S7 — Not in scope unless asked.** Mouse (click to focus, drag dividers or tabs), configurable shortcuts, renaming tabs, saving the layout between launches, new GPU drawing code (the bar and dividers are drawn with text, like everything else here).

## Tasks

- [x] **T1** (S3) Pane layout tree in `myterm-core`, pure: split, close, focus movement, resize, rectangles in cells. Route: inline. Evidence: RED 16/16 failing against stubs, then GREEN 16/16 (105 core tests). Commit: see Log L4.
- [x] **T2** (S2, S6) Tabs model in `myterm-core`, pure: new, close, next, previous, select, each tab holding a layout. Route: inline. Evidence: RED 15/15 failing against stubs, then GREEN 15/15 (120 core tests). Commit: see Log L5.
- [x] **T3** (S4, S5) Shortcut table in the app: key + modifiers + platform to an action, or no action. Route: inline. Evidence: RED 5 of 9 failing against a stub returning `None` (the other 4 assert `None` and pin existing behaviour), then GREEN 9/9. Commit: see Log L6.
- [ ] **T4** (S2, S3, S6) App integration: one session per pane, spawn and close, resize every pane, exit handling, shell menu on the focused pane. Route: inline. Commit: —
- [ ] **T5** (S2, S3, S5) Renderer: several panes, tab bar when there is more than one tab, dividers, focus marker. Route: inline. Commit: —
- [ ] **T6** (S1) Live check of the real window with a throwaway config. Route: inline. Commit: —
- [ ] **T7** (S4) Docs: README shortcuts table, CHANGELOG, ARCHITECTURE. Route: inline. Commit: —

## Log

- **L1 (user, verbatim):** "funciona en macos, ahora haynque agregar las tabs y las divisiones del terminal, con los shortcuts de teclado"
- **L2 (exploration):** `crates/app/src/main.rs` keeps a single `terminal: Option<Terminal>`; `Terminal::spawn(id, config, cols, rows, proxy)` owns the PTY and a `VtParser`; `UserEvent::Exit(id)` already ignores stale ids. `renderer.rs::render(&Grid, cursor)` draws only text with glyphon (no quads, no cell backgrounds; the cursor is the glyph U+2588), so the bar and dividers use text and box-drawing characters. `grid_size(size, cell)` gives the cell grid. `keys::encode` turns keys into bytes and is untouched.
- **L3 (route):** Large by the resume test (several deliverables, several sessions). No writer trigger holds: the units share the layout model, the app state and the renderer, so they run inline in order, one commit each.
- **L4 (T1 done):** `crates/core/src/layout.rs`: `Layout` (binary tree of splits), `Axis::{SideBySide,Stacked}`, `Direction`, `Rect`, `Divider`, `MIN_COLS=4`, `MIN_ROWS=2`. A divider costs one cell. `split` refuses (changes nothing) when a half would fall under the minimum or the id exists; `close` refuses the only pane and moves focus to the sibling's first leaf; `focus_direction` picks the nearest bordering pane facing the focused pane's centre, ties to the earlier pane; `resize_focused` moves the nearest split on that axis (Right/Down grow the first child) and reports whether anything moved. Test also checks that panes and dividers tile the area exactly.
- **L5 (T2 done):** `crates/core/src/tabs.rs`: `Tabs` owns the tabs and allocates pane ids unique across tabs (the app will use the same id as the session id, so `UserEvent::Exit(id)` maps straight to `close_pane`). `new_tab` opens right after the active tab; closing the active tab activates the one on its left (or the first), which also makes a failed spawn roll back cleanly (`close_pane(new_id)` restores the previous active tab; for a split, focus returns to the original pane). `Closed::{Pane,Tab,Last,Unknown}` tells the app what to do next. No tab titles in the core: the bar will be built by the app.
- **L6 (T3 done):** `crates/app/src/shortcuts.rs`: `Action` and the pure `action_for(key, mods, mac)`. Exact modifier matching, so Ctrl+T, Ctrl+W, Ctrl+D, Ctrl+Arrows, Alt+Arrows and Shift+Tab still reach the program; Ctrl+Shift+S/I are not in the table (main.rs owns them); AltGr (Ctrl+Alt) never selects a tab. macOS also gets Cmd+Shift+] / [ and accepts `}` / `{` because Shift changes the character on a US layout. Ctrl+PageUp/PageDown cycle tabs off macOS. Temporary `#![allow(dead_code)]` until T4 wires it up.
