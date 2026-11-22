//! Per-window native keyboard interpretation and physical pointer pairing.
//! Normalized shortcuts belong to interaction and text. Preserve the native
//! interpreted/companion key order when dispatching through these adapters.

#[cfg(any(target_os = "macos", test))]
pub(crate) mod macos;
#[cfg(not(target_os = "macos"))]
mod uninterpreted;
#[cfg(target_os = "macos")]
pub(crate) use macos::{KeyInterpretation, PointerButtons};
#[cfg(not(target_os = "macos"))]
pub(crate) use uninterpreted::{KeyInterpretation, PointerButtons};
#[cfg(test)]
mod tests;
