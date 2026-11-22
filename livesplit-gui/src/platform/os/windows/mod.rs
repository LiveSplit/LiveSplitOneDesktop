//! Windows backend modules and their native resource contracts.
//!
//! This module does not own application windows or choose rendering fallback.
//! Callers keep window/presentation operations on the UI thread and preserve the
//! native owners' documented cancellation, join and destruction order.

mod acrylic;
pub(crate) mod frame_scheduler;
mod handle;
pub(crate) mod popup;
pub(crate) mod preferences;
pub(crate) mod present;
pub(crate) mod window;

/// First Windows 11 build. Earlier supported builds use Windows 10 DWM.
pub(crate) const WINDOWS_11_BUILD: u32 = 22000;
