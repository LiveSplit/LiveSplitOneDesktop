//! The GUI's input vocabulary, shared by widgets, applications and windowing
//! backends.
//!
//! This module owns the names content uses for keys, key locations and pointer
//! cursors. It deliberately does not own input policy (shortcut matching, wheel
//! scaling, dialog keys), which lives with the widgets and in `platform::input`,
//! nor translation from native events, which belongs to each windowing backend.
//!
//! The key and cursor types come from the standalone `keyboard-types` and
//! `cursor-icon` crates, which winit also builds on and re-exports. Naming them
//! here rather than through `winit` keeps content independent of the windowing
//! backend while letting the winit backend pass them through unchanged.

pub use cursor_icon::CursorIcon;
// The aliases keep the names winit and our code have always used: `Code` and
// `Location` alone would be ambiguous next to the GUI's other modules.
pub use keyboard_types::{Code as KeyCode, Location as KeyLocation, NamedKey};
