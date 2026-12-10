//! Empty lifecycle source for backends using ordinary window-close delivery.
//!
//! It installs no native resources and allocates no queue. Windows and Linux
//! retain their existing close/activation behavior; the shared runner can use
//! the same lifecycle boundary without introducing wakes or idle work.

use crate::{
    GuiResult, WakeHandle,
    host::menu as menu_bar,
    input::NavigationAvailability,
    platform::{
        backend::NativeWindow,
        desktop::application::{Requests, editing},
    },
};
#[cfg(winit_backend)]
use winit::event_loop::EventLoopBuilder;

/// Eventless backend with no native ownership or scheduling side effects.
pub struct Session;

/// No responder-chain resource is installed on ordinary window backends.
pub struct WindowObserver;

impl WindowObserver {
    pub(crate) fn set_navigation(&self, _availability: NavigationAvailability) {}
}

impl Session {
    /// Ordinary window backends do not request native menu publications.
    pub const fn supports_menu_bar() -> bool {
        false
    }

    /// Retain the existing event-loop configuration on this backend. Only the
    /// winit backend has a builder to configure.
    #[cfg(winit_backend)]
    pub fn configure_event_loop(_builder: &mut EventLoopBuilder, _custom_menu: bool) {}

    /// No menu cache, allocation or native installation is needed here.
    pub fn sync_menu(&mut self, _menu: Option<&menu_bar::Definition>) {}

    pub fn sync_editing(&mut self, _editing: Option<editing::Publication>) {}

    /// These backends require no process activity assertion. In particular, do
    /// not sample application timer state or acquire its lock on an idle path.
    pub fn sync_background_activity(&mut self, _needed: impl FnOnce() -> bool) {}

    pub fn observe_window(&self, _window: &NativeWindow) -> GuiResult<Option<WindowObserver>> {
        Ok(None)
    }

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
    pub fn activate(&self, _window: &NativeWindow) {}

    /// No native resources or queued callbacks need detaching.
    pub fn shutdown(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::Session;

    #[test]
    fn background_activity_skips_application_queries_on_unsupported_backends() {
        Session.sync_background_activity(|| {
            panic!("the portable backend must not sample timing state")
        });
    }
}
