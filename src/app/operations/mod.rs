//! Executes continuations for document replacement, saving, cleaning and quit decisions.
//!
//! The pure decisions behind several of these, such as what to save before an
//! action, are state machines in the crate's `workflows` module and are tested
//! on their own. This module carries them out for the application: it opens
//! file choosers and questions, consumes their replies and applies the
//! results.

#[cfg(test)]
pub mod tests;

pub mod cleaning;
pub mod documents;
pub mod file_choices;
pub mod quit;
pub mod run;
