//! Shared descendant-before-owner resource release for native lifecycle boundaries.
//!
//! The caller supplies its UI-thread window/index collections and a popup-storage
//! clearing callback, so it need not expose the hierarchy's private vector. The
//! callback discards pending focus work and releases popup descendants without
//! content hooks. Ordinary resources then release while the render context is
//! still alive. Suspension, surface destruction and Runner Drop share this order;
//! native event-loop destruction is still a backend responsibility.

use crate::runtime::application::Runner;

impl<A> Runner<A> {
    pub(crate) fn release_surfaces(&mut self) {
        self.focused_window = None;
        self.windows.clear(|| self.popups.teardown());
    }
}

impl<A> Drop for Runner<A> {
    fn drop(&mut self) {
        // Native producers and delayed replies become inert before releasing
        // content or windows. Normal/error exit has already left the
        // windowing backend's event handler.
        self.native_application.shutdown();
        // Run before automatic field destruction can release context or owners.
        // No application callback runs during this resource-only cleanup.
        self.release_surfaces();
    }
}
