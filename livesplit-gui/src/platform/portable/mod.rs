//! Portable native policy where Windows-specific facilities are not used.
//!
//! Presentation stays in the independent softbuffer backend. These modules own no
//! application state; callers retain UI-thread windows and their native lifetimes.

pub(crate) mod frame_scheduler;
pub(crate) mod popup;
pub(crate) mod preferences;
pub(crate) mod window;
