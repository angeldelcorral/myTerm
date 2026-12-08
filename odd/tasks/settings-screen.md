# settings-screen

Objective: an in-app settings screen so users never edit `config.toml` by hand; release as 0.5.0.
Branch: feat/settings-screen. Delivery: ask-on-risk (user merges/publishes explicitly). Runner: `cargo test --workspace`.

## Specs

- S1: "una interfaz grafica que se encargue administrar la configuracion para que el usuario no tenga que tocar archivos de configuracion de forma manual"
- S2: "una interfaz que tenga para setear los valores de fuente, tamaño, estilo, seleccion de shell, tema para oh-my-posh/oh-my-zsh/oh-my-bash, etc"
- S3: "tembien un apartado de informacion de la aplicacion como version, buscar actualizaciones etc"
- S4 (assumption, not asked): the screen is an in-window overlay like help/picker/setup, opened with `Ctrl+,` (`Cmd+,` on macOS), driven by keyboard and mouse.
- S5 (assumption): every change is written to `config.toml` at once, preserving comments and unknown keys; font changes apply on restart, shell and themes apply to new tabs.

## Tasks

- [x] T1 (S1,S2,S5) core: key-preserving config writer, `font.bold`, oh-my-bash theme field, theme discovery. inline. done
- [x] T2 (S1-S3) core: `SettingsScreen` state, keys, render. inline. done
- [x] T3 (S2) app: bold font in renderer. inline. done
- [x] T4 (S1-S5) app: open/route keys and clicks, save, check-updates button, help text, README, CHANGELOG. inline. done

## Log

- L1 (2026-12-08): "ahora una nueva version 0.5.0 para agregar una interfaz grafica que se encargue administrar la configuracion para que el usuario no tenga que tocar archivos de configuracion de forma manual, una interfaz que tenga para setear los valores de fuente, tamaño, estilo, seleccion de shell, tema para oh-my-posh/oh-my-zsh/oh-my-bash, etc, tembien un apartado de informacion de la aplicacion como version, buscar actualizaciones etc"
