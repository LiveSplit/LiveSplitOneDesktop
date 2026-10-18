//! Application OS policy below concrete windows and timer workflows.
//!
//! These backends own platform decisions and facility adapters, not widget state,
//! application commands or native window lifetimes. Callers retain UI-thread
//! sequencing and each subsystem's documented lock/callback ownership contract.

pub(crate) mod app_icon;
pub(crate) mod browser;
pub(crate) mod capabilities;
pub(crate) mod input;
#[cfg(not(test))]
pub(crate) mod locale;
pub(crate) mod window_icon;
