//! Text editing, selection and document models. Callers supply presentation and native services.

pub(crate) mod accessible;
pub(crate) mod boundaries;
pub(crate) mod drag_preview;
pub(crate) mod editing;
pub mod editor;
pub mod markdown;
pub(crate) mod paragraph;
pub(crate) mod selection;
pub(crate) mod words;
