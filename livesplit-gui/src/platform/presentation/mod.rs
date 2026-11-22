//! Implements the portable presentation contract in the selected native backend.
//! Negotiate requirements before creating the window and release presenter
//! resources before releasing that window. The portable presentation module
//! owns frame admission, submission and recovery policy.

pub(crate) mod pacing;
#[cfg(not(target_os = "windows"))]
pub(crate) mod softbuffer;

pub(crate) mod context;
pub(crate) mod selected;
