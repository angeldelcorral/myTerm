//! myTerm core: terminal emulation (VT parser, screen grid), PTY and configuration.
//!
//! The core is platform-independent on purpose: it has no GUI or GPU
//! dependencies so it can be tested headlessly and reused by any frontend.

pub mod cell;
pub mod config;
pub mod grid;
pub mod picker;
pub mod pty;
pub mod vt;

pub use cell::{Attrs, Cell, Color};
pub use config::Config;
pub use grid::Grid;
pub use picker::ShellPicker;
pub use pty::{PtyError, PtyReader, PtySession};
pub use vt::VtParser;
