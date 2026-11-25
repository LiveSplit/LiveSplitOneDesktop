//! Native application services for the UI thread and desktop session.
//! Callers attach observers to a live window and release them before its owner.

pub(crate) mod application;
pub(crate) mod file_chooser;
#[cfg(target_os = "linux")]
pub(crate) mod portal;
pub(crate) mod preferences;
pub(crate) mod screen_color;
