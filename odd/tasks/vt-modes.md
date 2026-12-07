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
- [x] T5 — docs, differential check against the base commit, run real programs through the parser (S6)

## Evidence

- `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` clean after each task. Commits: T1 `f6b61a2`, T2 `5a08b1f`, T3 and T4 next in `git log`.
- **Differential (S6, Risk item 3):** 400 seeded random streams (text, cursor moves, erase, IL/DL, `ESC M/D/E/7/8`, `CSI S/T`, SGR, OSC, `?25`, plus resizes) fed to the base commit `c8147fc` (a `git worktree` in `mktemp -d`) and to HEAD: screens, cursor and history were byte-identical (3697 lines). The scratch test was not committed.
- **Real programs through the parser** (PTY, `TERM=xterm-256color`, isolated HOME, scratch test deleted): `less` entered the alternate screen with app-cursor mode, paged with space, and `q` restored "before-less / after-less"; `nvim` showed the file, `5j` and `Ctrl-F` moved, `:q` restored the main screen, and it enabled bracketed paste and mouse 1002+1006; `tmux` drew its status line, split into two panes, accepted typing, and detach restored the main screen.
- **Seen, not fixed (out of scope):** Neovim reports `E1568: Terminal did not respond to DSR request for 'background'` because device queries (`CSI c`, `CSI 6n`, OSC 11) get no answer. Added to the README roadmap.
- Not exercised in the real window: the app glue (keys in application mode, bracketed paste wrapping, wheel as arrows, cursor hiding); its pure parts (`keys::encode`, `clipboard::bracket`, `pointer::wheel_arrows`) have tests.

- Independent verifier (sonnet, read-only; 3000-seed fuzz in a scratch worktree, no panic, `abs_row`/`line_at` invariants held): S1-S6 PASS. Two findings fixed with tests: the hidden main screen's saved cursor did not follow its line when shrinking on the alternate screen (now same rules as a normal shrink), and invalid DECSTBM margins are now ignored like xterm instead of resetting the region and homing the cursor. Left as is: `ESC c` also resets the mouse modes (arguably correct), and a selection made on the alternate screen can drift after a resize (very low).

## Log

- L1 (2026-12-07) — "continua con el trabajo" → asked which of two paths; answer "1" (alternate screen and missing modes).
- Route: all tasks inline (each builds on the previous: no Writer trigger).
- Evidence before starting: `vt.rs` ignored `h`, `l`, `r` and every private sequence except the mouse modes; `Grid` had one screen, no scroll region, `line_feed`/`reverse_index`/`insert_lines`/`delete_lines`/`scroll_up`/`scroll_down` worked on the whole screen; `keys::encode` always sent CSI arrows.
