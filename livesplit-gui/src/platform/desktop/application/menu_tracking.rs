//! UI-thread tracking depth, independent of native menus and application state.
//!
//! A menu publication must not replace a hierarchy while AppKit tracks any of
//! its levels. Observers share this instance-local counter; only the final close
//! needs a wake to install a deferred publication. Late duplicate closes are inert.

use std::{cell::Cell, rc::Rc};

/// Shared depth for one publication, confined to the owning UI thread.
#[derive(Clone, Default)]
pub struct Tracking(Rc<Cell<usize>>);

impl Tracking {
    /// Any tracked parent or submenu postpones structural replacement.
    pub fn active(&self) -> bool {
        self.0.get() != 0
    }

    /// Enter one native level; each successful open must have a matching close.
    pub fn opened(&self) {
        self.0.set(
            self.0
                .get()
                .checked_add(1)
                .expect("menu tracking depth is bounded by live native menu levels"),
        );
    }

    /// Return true only when the final tracked level closes and needs a wake.
    pub fn closed(&self) -> bool {
        let depth = self.0.get();
        self.0.set(depth.saturating_sub(1));
        depth == 1
    }
}

#[cfg(test)]
mod tests {
    use super::Tracking;

    #[test]
    fn nested_tracking_holds_publication_until_the_final_close() {
        let tracking = Tracking::default();
        let observer = tracking.clone();
        assert!(!tracking.active());
        assert!(!observer.closed());
        observer.opened();
        observer.opened();
        assert!(tracking.active());
        assert!(!observer.closed());
        assert!(tracking.active());
        assert!(observer.closed());
        assert!(!tracking.active());
        assert!(!observer.closed());
    }
}
