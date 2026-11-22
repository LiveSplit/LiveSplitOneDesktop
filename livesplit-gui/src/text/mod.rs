//! Text editing, selection and document models. Callers supply presentation and native services.

pub(crate) mod boundaries;
pub mod editor;
pub mod markdown;
pub(crate) mod paragraph;
pub(crate) mod selection;
pub(crate) mod words;
