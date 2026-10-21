//! macOS facilities selected independently of Linux and Windows policy.
//!
//! Preserve the current software presentation, winit deadline scheduling and
//! unsupported-native-operation fallbacks. AppKit integration belongs behind
//! these interfaces; callers retain UI-thread windows and subscription lifetimes.

pub(crate) mod popup;

pub(crate) use crate::platform::{
    portable::{frame_scheduler, preferences, window},
    softbuffer as present,
};
