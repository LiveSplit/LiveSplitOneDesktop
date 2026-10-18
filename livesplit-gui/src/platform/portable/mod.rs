//! Portable native policy where Windows-specific facilities are not used.
//!
//! Presentation stays in the independent softbuffer backend. These modules own no
//! application state; callers retain UI-thread windows and their native lifetimes.

pub(super) mod frame_scheduler;
pub(super) mod popup;
pub(super) mod window;
