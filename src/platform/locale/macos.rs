//! macOS locale selection using the shared implementation.
//!
//! Preserve environment-based observation and leave caching/fallback to the caller.
//! Native locale observation is not implemented by this adapter.

pub use crate::platform::locale::portable::system_locale;
