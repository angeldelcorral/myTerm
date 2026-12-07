# Architecture

This document explains how myTerm is put together and why.

## Goals

1. **Small, understandable core.** Terminal emulation should be testable
   without a display, a GPU or a real terminal.
2. **Hard separation of concerns.** Parsing bytes, storing screen state and
   painting pixels are three different problems with three different lifetimes.
3. **One codebase, three platforms.** Linux, Windows and macOS share everything
   except the platform PTY, which `portable-pty` abstracts.
4. **Cheap to extend.** Tabs, splits and new renderers should not require
   touching the VT parser.

## Crates

| Crate | Kind | Responsibility |
|-------|------|----------------|
| `myterm-core` | library | VT/ANSI parsing, screen grid, scrollback, PTY session, config, pane layout and tabs |
| `myterm-update` | library | release lookup, throttle and skip state, verified installer download, hand-over to the installer; the network sits behind a trait so tests use a fake |
| `myterm-installer` | binary + library | install planner, embedded payload, text and TUI front ends; `--after-exit`/`--launch` for updates |
| `myterm` | binary | window, GPU surface, text rendering, input handling |

`myterm-core` has no GUI or GPU dependency. It is the crate that gets unit
tested and that any future frontend (TUI, web, mobile) could reuse.

## Updating

The pure parts (version comparison, release notes as plain text, the update
screen as a state machine) live in `myterm-core::update`. `myterm-update` does
the I/O behind an `Http` trait. The app starts a check on a thread, shows the
screen, downloads on another thread and then hands over: it starts the installer
with a pipe on its standard input and keeps the write end until it exits. The
installer (`--after-exit`) waits for that pipe to close, which is the moment
myTerm is gone, so no process ids are polled and it works the same on every OS.

Trust is narrow on purpose. Downloads must be HTTPS URLs under this project's
release path; the installer is only run after its SHA-256 matches the checksum
file of the same release; the only way to point updates elsewhere is
`MYTERM_UPDATE_SOURCE`, which is honoured only for `http://127.0.0.1:<port>` and
`http://localhost:<port>` (used by the tests). A checksum published next to the
installer protects against corruption and a tampered mirror, not against someone
who controls the GitHub release itself; there is no separate signature yet.

## Data flow

```
        ┌────────────┐   bytes    ┌────────────┐
 key ──▶│  Terminal   │──────────▶│   PTY      │──▶ child process
        │  (app)      │            │ (portable- │
        └────┬───────┘            │  pty)      │
             │ snapshot()          └─────┬──────┘
             ▼                          │ output bytes
        ┌────────────┐   Grid     ┌──────▼─────┐
        │  Renderer   │◀──────────│ reader     │
        │ (wgpu+glyph)│            │ thread     │
        └────────────┘            │  │         │
             ▲                    │  ▼         │
             │   UserEvent::Wake  │ VtParser   │
             └────────────────────┤ (Arc<Mutex>)
                                  └────────────┘
```

1. Keyboard input is encoded to terminal byte sequences and written to the PTY.
2. A dedicated reader thread pulls child output, feeds `VtParser`, and sends a
   `UserEvent::Wake` through the `winit` event loop proxy.
3. On `RedrawRequested`, the app clones a grid snapshot of every visible pane
   and hands them to the renderer, each at its cell offset, which paints them,
   the cursor of the focused pane, and the tab bar and dividers.

## Tabs and panes

`myterm-core::tabs::Tabs` is an ordered list of `layout::Layout`s, one per tab.
A `Layout` is a binary tree of splits that divides a rectangle of cells (a
divider costs one cell) and answers where each pane goes, which neighbour a
direction reaches, and how a resize moves a divider. Both are pure data and
arithmetic with no sessions in them, so they are tested headlessly.

`Tabs` hands out pane ids that are unique across tabs. The app keeps
`HashMap<PaneId, Terminal>` beside it: one PTY and one `VtParser` per pane.
Session ids are separate from pane ids, so a session replaced by a shell switch
or killed from the keyboard is told apart when its `UserEvent::Exit` arrives.

`app::shortcuts::action_for` is a pure table from key, modifiers and platform to
an `Action`; any key it does not list is encoded for the program as before.
`app::chrome` turns the tab labels and dividers into text runs, so the renderer
needs no drawing primitive beyond text. The tab bar takes one row and exists only
with more than one tab.

## The core

### `cell.rs`

`Color` (`Default`, `Indexed(u8)`, `Rgb`), `Attrs` (foreground, background,
bold, italic, underline, reverse, hidden) and `Cell` (character + attributes).

### `grid.rs`

The screen is a `Vec<Vec<Cell>>` with a cursor, a bounded scrollback buffer and
operations for printing, line feed, carriage return, backspace, tab, erase,
insert/delete and resize. It owns all screen state; the parser only calls into
it.

### `vt.rs`

An incremental byte-level state machine. It handles printable ASCII, UTF-8
sequences (including multi-byte characters split across reads), C0 controls,
CSI sequences (cursor movement, erase, insert/delete, scroll) and SGR
(including 256-color and 24-bit truecolor). It exposes `feed`, `grid`,
`grid_mut` and `bell_count`.

### `pty.rs`

`PtySession::spawn` opens a PTY pair through `portable-pty` and returns the
session plus a `PtyReader` that can be moved to a background thread. The session
handles writes, resize and child termination.

### `config.rs`

A serde/TOML model with defaults at every level, so a partial or missing config
never fails startup. `resolved_shell` falls back to `$SHELL` then `/bin/sh`,
`default_path` implements the XDG config location, `shell_env` merges explicit
`[env]` entries with the derived `ZSH_THEME`/`POSH_THEME` theme variables, and
`available_shells` lists executable shells on `PATH`.

## The app

### `terminal.rs`

Bridges the PTY and the parser: spawns the configured shell, starts the reader
thread, and keeps the parser behind an `Arc<Mutex<...>>`. `snapshot` returns a
`Grid` clone and the cursor for rendering.

### `renderer.rs`

Owns the wgpu instance, surface, device, queue and the glyphon pipeline. It
measures a monospace cell once, groups same-colored runs per row, shapes them
with cosmic-text and draws them with glyphon. Theme colors are parsed from
`#rrggbb` with per-field fallback to defaults.

### `main.rs`

A `winit` 0.30 `ApplicationHandler` wired to `UserEvent::{Wake, Exit}`. It
creates the window and renderer on `resumed`, translates keyboard input into
terminal sequences (including Ctrl/Cmd letters), resizes the grid on window
resize, and tears down the child on close.

## Platform notes

- **Linux:** wgpu selects Vulkan or OpenGL; winit uses X11 or Wayland.
- **Windows:** `portable-pty` uses ConPTY; wgpu prefers DX12.
- **macOS:** Unix PTY; wgpu uses Metal.

## Testing strategy

Emulation is verified headlessly in `myterm-core`: parser tests feed byte
streams (including split sequences and invalid UTF-8 boundaries) and assert grid
state, and config tests round-trip TOML and check partial-config defaults. GPU
and window code is kept thin so it does not need unit tests; it is verified by
running the binary in a display session.

## Design decisions

- **Own VT parser instead of a crate.** A small, auditable state machine that
  emits into our own grid keeps the core dependency-light and fully testable,
  and avoids coupling emulation to a specific rendering model.
- **Snapshot rendering.** The renderer never locks the parser while drawing;
  it works on a cloned grid. This keeps the reader thread unblocked.
- **Raw winit + wgpu instead of a GUI framework.** It is the smallest surface
  that gives full control over the terminal grid and survives long-term.
