//! Executes continuations for document replacement, saving, cleaning and quit decisions.

#[cfg(test)]
pub mod tests;

pub mod cleaning;
pub mod documents;
pub mod file_choices;
pub mod quit;
pub mod run;
