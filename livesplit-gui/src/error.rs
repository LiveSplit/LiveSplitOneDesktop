//! Shared fallible-operation contract, independent of runtime and native backends.
//!
//! This module owns only the error vocabulary. It does not log, localize or recover
//! errors; callers decide how to handle them at their subsystem boundary.

use std::error::Error;

/// A GUI operation's value or original error, without requiring thread-safe errors.
///
/// UI-thread operations may return errors that cannot be sent between threads.
/// Keeping the boxed error unrestricted preserves that existing public contract.
pub type GuiResult<T> = Result<T, Box<dyn Error>>;
