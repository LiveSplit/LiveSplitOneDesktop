//! Native application services for the UI thread and desktop session.
//! Callers attach observers to a live window and release them before its owner.

pub(crate) mod application;
pub(crate) mod file_chooser;
pub(crate) mod preferences;
