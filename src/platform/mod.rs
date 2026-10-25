//! Application OS policy below concrete windows and timer workflows.
//!
//! These backends own platform decisions and facility adapters, not widget state,
//! application commands or native window lifetimes. Callers retain UI-thread
//! sequencing and each subsystem's documented lock/callback ownership contract.

pub mod app_icon;
pub mod browser;
pub mod capabilities;
pub mod dialog;
pub mod hotkey_access;
pub mod input;
#[cfg(not(test))]
pub mod locale;
pub mod window_icon;
