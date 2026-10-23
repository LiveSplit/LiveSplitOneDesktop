//! Empty lifecycle source for backends using ordinary window-close delivery.
//!
//! It installs no native resources and allocates no queue. Windows and Linux
//! retain their existing close/activation behavior; the shared runner can use
//! the same lifecycle boundary without introducing wakes or idle work.

use crate::{GuiResult, WakeHandle, platform::application::Requests};
use winit::window::Window;

/// Eventless backend with no native ownership or scheduling side effects.
pub struct Session;

impl Session {
    /// Match the native constructor without registering any callback or wake.
    pub fn new(_wake: WakeHandle) -> GuiResult<Self> {
        Ok(Self)
    }

    /// No native lifecycle events exist on this backend.
    pub fn take_requests(&self) -> Requests {
        Requests::new()
    }

    /// There is no native termination exchange to reply to.
    pub fn reply_to_termination(&self, _allowed: bool) {}

    /// Ordinary window-close exit never waits for a native reply.
    pub fn termination_pending(&self) -> bool {
        false
    }

    /// No reopen request is produced here; preserve existing activation policy.
    pub fn activate(&self, _window: &dyn Window) {}

    /// No native resources or queued callbacks need detaching.
    pub fn shutdown(&mut self) {}
}
