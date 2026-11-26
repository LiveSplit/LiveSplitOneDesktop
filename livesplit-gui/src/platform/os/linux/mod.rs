//! Linux desktop facilities behind the common platform interfaces.
//!
//! Desktop services are discovered at runtime and work with both Wayland and X11.
//! Rendering and window ownership remain in their existing backends; callers
//! retain each subscription for its originating application's lifetime.

pub(crate) mod activation;
pub(crate) mod popup;
pub(crate) mod preferences;

pub(crate) use crate::platform::{
    os::portable::{frame_scheduler, window},
    presentation::softbuffer as present,
};
