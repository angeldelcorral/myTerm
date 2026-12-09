# settings-window

Objective: 1.0.0 settings interface in its own graphical OS window (iTerm2-style), replacing the in-terminal overlay. Slice 1: second window, sidebar of pages, existing settings moved inside.
Branch: feat/settings-window. Delivery: ask-on-risk (user publishes explicitly). Runner: `cargo test --workspace`.

## Specs

- S1: "la version 1.0.0 va a contener una interfaz de configuracion como la de itemr2"
- S2: "un solo perfil por ahora"
- S3: "me gustaria una interfaz grafica, no como esta atualmente que es dentro de la terminal seleccionar con enter cambiar los estados, la prefiero mas dinamica y esteticamene visible"
- S4: "podria ser una ventana flotante, no una terminal, algo mucho mas vistoso agradable"
- S5: "la ventana del sistema aparte" (a second OS window, not a panel inside the terminal window)
- S6 (assumption): slice 1 = window + sidebar of pages (General, Appearance, Shell, Updates) + the existing rows editable inside it by mouse and keyboard; every change saved at once like today (`apply_change`).
- S7 (assumption): the existing shortcut (`Settings` command) opens/focuses the new window; the old overlay is removed once the window covers every row.

## Tasks

- [x] T1 (S6) core: pages + structured row view + select/activate/adjust on `SettingsScreen`. inline.
- [x] T2 (S3-S5) app: `canvas.rs` pixel renderer for a window (rects + text). inline.
- [x] T3 (S3-S7) app: settings window (layout, hit testing, input), wired to the Settings command, overlay removed. inline.
- [x] T4 (S1) docs: README, CHANGELOG, help text.
- [x] T5 (S6) slice 2: Colors page: `palette.rs` (keys, presets, hex check), color rows + presets in `SettingsScreen`, color control + live preview in the window, live theme apply. inline.
- [x] T6 (S7) core: removed the old in-terminal settings drawing. inline.

- [x] T7 (S6) slice 3a: Scrollback (Terminal page) and Window page (title live, initial size next start). inline.
- [x] T8 (S6) slice 3b: scrolling content area in the window (wheel, keyboard, clipped). inline.
- [x] T9 (S6) slice 3c: Keys page: list, capture a chord, conflicts refused, unbind, reset all (needs `Config::remove_value`). inline.
- [x] T10 (S6) slice 4a: Cursor page (shape, blink) + move the font rows to a Text page. inline.
- [x] T11 (S6) slice 4b: Text page: line height, ligatures. inline.
- [x] T12 (S6) slice 4c: window opacity (alpha surface, translucent backgrounds only). inline.

## Log

- Not yet seen in a real window: unit tests cover core page model and the layout/hit testing only. Needs a manual look (`cargo run`, `Ctrl+,`).

- L1 (2026-12-08): "la version 1.0.0 va a contener una interfaz de configuracion como la de itemr2, investiga con playwarite los menus, las funcionalidades almacena las imagenes encontradas en una carpeta dentro del proyecto para revisarlas antes de iniciar el trabajo"
- L2 (2026-12-08): "un solo perfil por ahora, me gustaria una interfaz grafica, no como esta atualmente que es dentro de la terminal seleccionar con enter cambiar los estados, la prefiero mas dinamica y esteticamene visible, podria ser una ventana flotante, no una terminal, algo mucho mas vistoso agradable"
- L3 (2026-12-08): "la ventana del sistema aparte"
- L4 (2026-12-08): "sí, empieza con el primer slice"
- L5 (2026-12-08): "sigue con la página de colores"
- L6 (2026-12-08): "sigue con scrollback, window y keys"
- L7 (2026-12-08): "sigue con cursor, texto y opacidad"
- Route: all inline (one understood change per task, no parallel units).
