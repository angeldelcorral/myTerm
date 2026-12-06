# Contributing to myTerm

Thanks for taking the time to contribute. This guide keeps changes easy to
review and the project healthy.

## Getting started

1. Fork the repository and clone your fork.
2. Install a recent stable Rust toolchain (see `rust-toolchain.toml`).
3. Build and test:

   ```sh
   cargo build --release -p myterm
   packaging/build.sh   # only when working on the installer: myterm first, then the installer
   cargo test --workspace
   ```

4. Run the linters before pushing:

   ```sh
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   ```

The GUI needs a desktop session to run. The core library builds and tests
headlessly, so most contribution work needs no display.

## What to work on

- Check open issues for `good first issue` and `help wanted` labels.
- For anything non-trivial, open an issue first so we can agree on the approach.
- Read [`ARCHITECTURE.md`](ARCHITECTURE.md) before changing the core.

## Project layout

- `crates/core` (`myterm-core`): VT parser, grid, PTY, config. No GUI/GPU.
- `crates/app` (`myterm`): window, renderer, input.

Keep emulation changes in the core and presentation changes in the app. If you
need a new capability from the core, add it as a small, documented method rather
than reaching across the boundary.

## Coding guidelines

- Match the surrounding style. Run `cargo fmt`.
- No warnings: `cargo clippy --workspace --all-targets -- -D warnings` must pass.
- Comments and identifiers in English. Explain intent, not mechanics.
- Keep public APIs documented and minimal.
- Add a test for every behavior change in the core. Parser changes should cover
  the byte sequences you touched, including sequences split across reads.

## Commits

- Use [Conventional Commits](https://www.conventionalcommits.org/): `feat:`,
  `fix:`, `docs:`, `refactor:`, `test:`, `chore:`, `perf:`, `build:`, `ci:`.
- Keep commits focused and reviewable. Separate refactors from behavior changes.
- Do not add AI attribution or `Co-Authored-By` trailers.

## Pull requests

- Describe the problem and the solution; link related issues.
- Include tests for behavior changes and update docs when user-facing behavior
  changes.
- Keep pull requests reasonably scoped. Large changes are welcome if split into
  reviewable commits.
- Confirm `cargo test`, `cargo fmt --check` and `cargo clippy -D warnings` pass.

## License

By contributing you agree that your contributions are licensed under the MIT
License, the same as the project.
