//! myTerm core: terminal emulation (VT parser, screen grid), PTY and configuration.
//!
//! The core is platform-independent on purpose: it has no GUI or GPU
//! dependencies so it can be tested headlessly and reused by any frontend.

pub mod cell;
pub mod cli;
pub mod config;
pub mod default_terminal;
pub mod grid;
pub mod help;
pub mod keymap;
pub mod layout;
pub mod modes;
pub mod mouse;
mod overlay;
pub mod palette;
pub mod picker;
pub mod pty;
pub mod selection;
pub mod settings;
pub mod setup;
pub mod tabs;
pub mod tabtitle;
pub mod themes;
pub mod update;
pub mod view;
pub mod vt;
pub mod welcome;

pub use cell::{Attrs, Cell, Color};
pub use config::Config;
pub use grid::Grid;
pub use picker::{shell_hint, ShellPicker};
pub use pty::{PtyError, PtyReader, PtySession, PtyWriter};
pub use selection::{Granularity, Selection};
pub use setup::{command_line, SetupAction, SetupMenu};
pub use view::ScrollView;
pub use vt::VtParser;
