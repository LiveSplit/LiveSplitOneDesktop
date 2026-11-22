//! Read-only observations for the selected native popup-lifetime fixtures.
//!
//! These helpers own no state or platform policy. Only Windows/Linux desktop
//! fixtures inspect native entries and pending focus; other tests use the common
//! hierarchy queries instead of compiling unused native trace helpers.

use crate::runtime::application::runner::popups::{
    hierarchy::PopupHierarchy, lifecycle::ClosingPopup,
};

impl<P: ClosingPopup, U> PopupHierarchy<P, U> {
    // Only the Windows/Linux desktop fixtures inspect indexed native entries.
    // Keep this observation out of targets without those fixtures.
    pub(crate) fn entries(&self) -> &[P] {
        &self.entries
    }

    // Native focus traces are currently implemented only for these platforms.
    pub(crate) fn pending_focus(&self) -> impl Iterator<Item = &(P::Id, U)> {
        self.pending_focus.iter()
    }
}
