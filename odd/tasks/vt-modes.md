# Feature: alternate screen, scroll regions and terminal modes

Objective: make full-screen programs (vim, less, tmux, htop) draw correctly and let the wheel and paste behave as they expect.
Branch: `feat/vt-modes` (stacked on `feat/mouse`, which it needs for the wheel and paste) · Delivery: `ask-on-risk` (no push, tag or release without the user's say-so) · Test runner: `cargo test --workspace`.

## Specs

- **S1 — Request.** "continua con el trabajo" answering "Pantalla alterna y modos que faltan (también regiones de scroll y bracketed paste), para que vim, less y tmux se vean bien y la rueda se convierta en flechas en ellos." with "1".
- **S2 — Scroll regions.** `CSI t ; b r` (DECSTBM) sets the region; line feed, reverse index, `CSI S/T`, insert and delete lines work inside it. Without a region everything scrolls exactly as before.
- **S3 — Alternate screen.** `CSI ? 1049 h/l` (save cursor, switch, clear; restore on leave), and `? 47` / `? 1047`. The main screen and its history come back untouched; the alternate screen adds nothing to the history and is never shown scrolled back.
- **S4 — Modes.** `? 2004` bracketed paste (a paste is wrapped in `ESC[200~` … `ESC[201~`), `? 1` application cursor keys (arrows, Home, End send `ESC O x`), `? 25` cursor visibility.
- **S5 — Wheel.** On the alternate screen, when the program did not ask for the mouse, the wheel sends Up/Down arrow keys (the xterm "alternate scroll" behavior, always on, assumption) instead of scrolling the history.
- **S6 — Existing behavior.** Plain shell use (output, scrollback, resize, selection, mouse reporting, keyboard) is unchanged; checked by comparing old and new screens over a corpus of byte streams.
- **Not in scope:** wrapped-line tracking, `CSI ? 1007` as a toggle, wide characters, character sets.

## Tasks

- [x] T1 — core: scroll regions (S2, S6) — Risk: item 3 (shared scroll code)
- [x] T2 — core: alternate screen + modes 47/1047/1049 (S3)
- [x] T3 — core: bracketed paste, application cursor keys and cursor visibility modes (S4)
- [x] T4 — app: keys, paste wrapping, cursor visibility, wheel as arrows, selection/view reset on a screen switch (S4, S5)
- [ ] T5 — docs, differential check against the base commit, run real programs through the parser (S6)

## Log

- L1 (2026-12-07) — "continua con el trabajo" → asked which of two paths; answer "1" (alternate screen and missing modes).
- Route: all tasks inline (each builds on the previous: no Writer trigger).
- Evidence before starting: `vt.rs` ignored `h`, `l`, `r` and every private sequence except the mouse modes; `Grid` had one screen, no scroll region, `line_feed`/`reverse_index`/`insert_lines`/`delete_lines`/`scroll_up`/`scroll_down` worked on the whole screen; `keys::encode` always sent CSI arrows.
