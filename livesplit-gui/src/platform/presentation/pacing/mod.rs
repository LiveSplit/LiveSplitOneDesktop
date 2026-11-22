//! Selected deadline scheduler below application frame/deadline policy.
//!
//! Native workers own wake synchronization and shutdown, never frame admission or
//! application state. Callers keep the startup wake guard alive for their whole
//! startup scope, schedule deadlines before applying selected control flow and
//! preserve scheduler lifetimes and independent native presentation waits.

pub(crate) use crate::platform::pacing_backend::{
    FrameWakeScheduler, frame_wait_deadline, start_frame_wake_scheduler,
};

#[cfg(test)]
mod tests;
