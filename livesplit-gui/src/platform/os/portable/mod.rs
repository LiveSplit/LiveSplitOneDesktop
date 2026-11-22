//! Shared fallback facilities reused by explicitly selected native backends.
//!
//! Presentation stays in the independent softbuffer backend. OS-specific parenting
//! and visibility barriers remain in their backends. These modules own no
//! application state; callers retain UI-thread windows and their native lifetimes.

pub(crate) mod frame_scheduler;
pub(crate) mod popup;
pub(crate) mod preferences;
pub(crate) mod window;
