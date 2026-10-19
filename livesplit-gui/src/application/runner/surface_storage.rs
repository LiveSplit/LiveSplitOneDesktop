//! Shared descendant-before-owner resource release for native lifecycle boundaries.
//!
//! The caller supplies its UI-thread window/index collections and a popup-storage
//! clearing callback, so it need not expose the hierarchy's private vector. The
//! callback discards pending focus work and releases popup descendants without
//! content hooks. Ordinary resources then release while the render context is
//! still alive. Suspension, surface destruction and Runner Drop share this order;
//! native event-loop destruction is still a backend responsibility.

use super::super::Runner;
use std::collections::HashMap;

#[cfg(test)]
mod tests;

pub(super) fn clear<K, W, I, V>(
    windows: &mut HashMap<K, W>,
    window_ids: &mut HashMap<I, V>,
    clear_popups: impl FnOnce(),
) {
    // A native parent must not disappear while a child still owns presentation
    // resources. Bulk release deliberately bypasses normal content/focus hooks.
    clear_popups();
    windows.clear();
    window_ids.clear();
}

impl<A> Runner<A> {
    pub(super) fn release_surfaces(&mut self) {
        clear(&mut self.windows, &mut self.window_ids, || {
            self.popups.teardown()
        });
    }
}

impl<A> Drop for Runner<A> {
    fn drop(&mut self) {
        // Run before automatic field destruction can release context or owners.
        // No application callback runs during this resource-only cleanup.
        self.release_surfaces();
    }
}
