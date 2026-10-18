//! Compatibility path for the platform-owned decoded application-icon cache.
//!
//! Native decoding, cache ownership and cleanup live below platform/app_icon;
//! callers keep the existing borrowed-pixel API without acquiring native handles.

pub use crate::platform::app_icon::decoded_rgba;
