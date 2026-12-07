# Feature: update myTerm in place, with an update notice

Objective: tell the user a new version exists, show what is new, and update without reinstalling by hand.
Branch: `feat/self-update` (stacked on `feat/tabs-splits`, both touch `main.rs`) · Delivery: `ask-on-risk` (no push, tag or release without the user's say-so) · Test runner: `cargo test --workspace`.

## Specs

- **S1 — Request.** "agrega la funcionalidad de actualizar a nueva version y no reinstalar el emulador de terminal". Then: "megustaria que el sistema pidiera cerrar la app antes de actualizar y luego continuar con la instalacion, como se actualizan las aplicaciones normalmaente, con un aviso de update y las caracteristicas nuevas de la actualizacion, un boton con la opcion de skip de esta version etc"
- **S2 — Notice.** In the background, at most once every 24 hours, myTerm looks up the latest GitHub release. When it is newer than the running version and the user has not skipped it, myTerm shows an update screen with the new version, the current one and the release notes.
- **S3 — Choices.** Update now; Skip this version (remembered, and a later version is announced again); Later (asked again at the next check).
- **S4 — Update flow.** Update now first asks to close myTerm and says how many tabs and panes are open. Once confirmed, myTerm closes; the installer waits for it to be gone, installs over the existing copy (the installer's backup rules are unchanged) and starts myTerm again.
- **S5 — Safety (assumption).** HTTPS only, downloads pinned to this project's release URLs, SHA-256 checked before anything is run; a failed download changes nothing and says why. Only a copy the installer put there is updated (the install location is derived from where the running binary is); any other copy is told where to download.
- **S6 — Manual check (assumption).** `Ctrl+Shift+U` checks now, ignoring the skip and the 24 hours, and says when myTerm is up to date.
- **S7 — Opt out (assumption).** `[update] check = false` in `config.toml`, or the environment variable `MYTERM_NO_UPDATE_CHECK`, turns the background check off. The check sends an anonymous HTTPS request to api.github.com, which is documented.
- **S8 — Not in scope unless asked.** Signature checks beyond SHA-256, delta updates, updating without asking, a pre-release channel, Linux on ARM (no installer is published), updating from the installer's own screens.

## Tasks

- [x] **T1** (S2, S3, S4) Pure logic in `myterm-core`: version parsing and comparison, installer asset name per platform, release notes as plain text, the update screen (states, keys, rendering). Route: inline. Evidence: RED 19/19 failing against stubs, then GREEN 19/19 (140 core tests). Commit: see Log L4.
- [ ] **T2** (S2, S5, S6, S7) New crate `myterm-update`: release JSON, URL pinning, check with throttle and skip state, download with SHA-256, hand-off command, derived install prefix; the network behind a trait so tests use a fake. Route: inline. Commit: —
- [ ] **T3** (S4) Installer flags that make the hand-off work: wait for myTerm to exit, and start it afterwards. Route: inline. Commit: —
- [ ] **T4** (S2, S3, S4, S6, S7) App: config key, background check, events, update screen, `Ctrl+Shift+U`, hand-off and exit. Route: inline. Commit: —
- [ ] **T5** (S4) End-to-end check against a local fake release server and a temporary prefix; installer smoke test covers the new flags. Route: inline. Commit: —
- [ ] **T6** Docs: README, CHANGELOG, ARCHITECTURE. Route: inline. Commit: —

## Log

- **L1 (user, verbatim):** "agrega la funcionalidad de actualizar a nueva version y no reinstalar el emulador de terminal"
- **L2 (decision, verbatim):** I offered two designs (update inside myTerm, or update from the installer) and recommended the installer. The user answered with the experience they want: "megustaria que el sistema pidiera cerrar la app antes de actualizar y luego continuar con la instalacion, como se actualizan las aplicaciones normalmaente, con un aviso de update y las caracteristicas nuevas de la actualizacion, un boton con la opcion de skip de esta version etc". So: the notice, the notes and the choices live in myTerm; the replacing of files stays with the installer, which already knows every platform's layout and backups.
- **L3 (route and risk):** Large by the resume test. No writer trigger: units are sequential and share the state types, so everything runs inline. Risk: items 2 and 5 (it downloads and runs code; it is the delivery path). The independent-verifier trigger would fire, but this session's Agent tool says not to spawn agents unless the user asks, so adversarial probes are run inline instead and the limit is reported.
- **L4 (T1 done):** `crates/core/src/update.rs`. `Version::parse` takes only `X.Y.Z` / `vX.Y.Z` (pre-release suffixes, `V`, spaces and extra parts are rejected, so a `-rc` tag can never be offered); `is_newer` is strict `>` on numbers. `installer_asset(os, arch)` maps Rust's `OS`/`ARCH` to the four published installer names and returns `None` otherwise (Linux ARM). `plain_notes` turns the GitHub release body into plain lines (headings, bullets, bold, code, links, one blank line at most). `UpdatePrompt` is a state machine: Offer -> Confirm -> Downloading, with Failed (Enter goes back to Confirm) and UpToDate; `S` skips (returns the version), `L`/Esc close, Up/Down scroll the notes with the limit measured by the last render. A copy the installer did not install (`installable: false`) shows the download page and cannot start an update. Skip/Later do nothing once the confirmation or the download is showing, and a second Enter during the download does not start a second one.
