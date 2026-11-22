//! Shared fallback facilities reused by explicitly selected native backends.
//!
//! Presentation stays in the independent softbuffer backend. OS-specific parenting
//! and visibility barriers remain in their backends. These modules own no
//! application state; callers retain UI-thread windows and their native lifetimes.

#[cfg(not(target_os = "macos"))]
pub(crate) mod application;
#[cfg(not(target_os = "windows"))]
pub(crate) mod frame_scheduler;
#[cfg(not(target_os = "windows"))]
pub(crate) mod popup;
#[cfg(not(target_os = "windows"))]
pub(crate) mod preferences;
#[cfg(not(target_os = "macos"))]
pub(crate) mod scroll_regions;
#[cfg(not(target_os = "macos"))]
pub(crate) mod switch;
#[cfg(not(target_os = "macos"))]
pub(crate) mod text_editor;
#[cfg(not(target_os = "windows"))]
pub(crate) mod window;
