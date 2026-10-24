//! macOS facilities selected independently of Linux and Windows policy.
//!
//! Native preferences own their subscription independently of windows. Software
//! presentation, winit deadline scheduling and unsupported window operations
//! retain their fallbacks; callers retain UI-thread windows and native lifetimes.

pub(crate) mod popup;
pub(crate) mod preferences;

pub(crate) use crate::platform::{
    portable::{frame_scheduler, window},
    softbuffer as present,
};
