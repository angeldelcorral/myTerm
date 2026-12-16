# Settings UI for 1.0.0: what iTerm2 has, what myTerm has, what is missing

Sources: `iterm2-preferences-docs.md` and `images/` in this folder. iTerm2 is a
reference for *structure*, not a feature checklist: myTerm is cross-platform
and keyboard-first, so several iTerm2 items are out of scope on purpose.

## What myTerm has today

- In-terminal settings screen (overlay, `settings.rs`)
  with rows: shell, font family, font size, bold text, oh-my-zsh / oh-my-bash /
  oh-my-posh theme, update check at startup, check now, default terminal.
- `config.toml` only (no UI) for: `scrollback`, `window` (width, height,
  title), `[env]`, `[keys]` shortcuts, `[theme]` foreground, background,
  cursor, selection colors, `[shell_integration]`.
- Tabs, split panes, broadcast, shell picker, set-up menu, help screen.

## iTerm2 structure (what to mirror)

Eight top-level tabs: General, Appearance, Profiles, Keys, Arrangements,
Pointer, Shortcuts, Advanced. Profiles has nine sub-tabs: General, Colors,
Text, Window, Terminal, Session, Keys, Advanced, Web. A search field filters
every setting across tabs.

## Gap, by priority

### Must have for 1.0.0 (settings that already exist in config but have no UI)

1. **Colors page**: foreground, background, cursor, selection background and
   foreground as editable swatches or hex fields, with live preview. Today
   these are only editable in `config.toml`.
2. **Scrollback**: lines kept (iTerm2: "Scrollback lines", "Unlimited").
3. **Window**: initial width/height, title.
4. **Keys**: list the shortcut table and rebind from the UI (iTerm2 Keys tab).
5. **Grouping**: split the single flat list into pages (General, Appearance,
   Colors, Keys, Shell, Updates) instead of one scroll.
6. **Search** over settings.
7. **Reset to default** per setting and per page.

### Should have (new behavior, small)

8. **Color presets**: ship a few themes selectable from the Colors page
   (iTerm2: "Color Presets"), plus the 16 ANSI colors editable.
9. **Cursor**: shape (block, bar, underline) and blinking.
10. **Minimum contrast** slider (iTerm2 Colors): same goal as the selection
    contrast fix, applied to all text.
11. **Text**: line spacing, ligatures toggle, non-ASCII font fallback.
12. **Window**: opacity/transparency, padding.
13. **Terminal**: bell behavior (silence, visual), "confirm before closing".
14. **Session**: working directory for new tabs (home, previous, custom);
    "quit when the last window closes".
15. **Copy on select** and paste behavior (Pointer tab).

### Later / likely out of scope

- Profiles as named objects with tags, badges, triggers, automatic profile
  switching, smart selection rules, status bar, hotkey window, arrangements,
  password manager, web profiles. These are large features, not settings.
- Options-key-as-meta and "natural text editing" key presets: revisit if
  users on macOS ask.

## Decisions

- **Single profile for 1.0.0** (decided). "Profiles" collapses into
  Appearance/Colors/Text/Session pages. Keep the config layout compatible with
  adding `[[profile]]` later.
- **Graphical settings window, not the terminal overlay** (decided). It must be
  dynamic and visually appealing: pages in a sidebar, swatches, sliders,
  toggles, live preview, mouse and keyboard. The current `settings.rs` overlay
  (Enter to change values) is replaced.
- **A separate system window** (decided): a second OS window, movable, living
  beside the terminal window, not a panel drawn inside it.
- **Save model**: live-apply and write on change (current behavior), with a
  per-setting reset.

## Suggested slicing

1. Page navigation + search + reset (structure only, existing rows move in).
2. Colors page with live preview (items 1, 8).
3. Scrollback, Window, Keys pages (items 2-4).
4. Cursor, Text, Terminal, Session settings (items 9-15), one slice each.
