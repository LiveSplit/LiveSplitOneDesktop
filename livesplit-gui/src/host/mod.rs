//! Window-system contracts and UI-thread handles shared by content, native adapters and the runner.

#[cfg(native_text)]
pub(crate) mod document;
pub mod file_chooser;
pub(crate) mod frame;
pub mod menu;
pub(crate) mod scroll;
pub(crate) mod switch;
pub(crate) mod tasks;
pub(crate) mod wake;
pub(crate) mod window;
