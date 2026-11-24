//! Identifies the opening control independently of native focus and popup lifetime.
//! Clone an existing identity for a result or close command addressed to that opener.
//! An opener can observe the lifetime of its displayed popup without retaining
//! a native window. Queuing a request alone does not change its expanded state.

use std::{cell::Cell, rc::Rc};

/// Stable identity shared by one control and the overlay requests it makes.
#[derive(Clone, Debug)]
pub struct PopupSourceId(Rc<Cell<Option<usize>>>);

impl PopupSourceId {
    pub fn new() -> Self {
        Self(Rc::default())
    }

    /// Opt this opener into expanded-state publication. Rebuilding a widget
    /// around the same source must preserve any currently visible opening.
    pub fn observe_expansion(&self) {
        if self.0.get().is_none() {
            self.0.set(Some(0));
        }
    }

    /// Report visibility across opens and dismissals, including Escape. Returns
    /// `None` for sources that did not opt into owner accessibility updates.
    pub fn expanded(&self) -> Option<bool> {
        self.0.get().map(|count| count != 0)
    }

    /// Register only a fully constructed popup. Its owner consumes the dirty
    /// flag after popup commands settle, including dismissal without a result.
    pub(crate) fn visible(&self, owner_changed: &Rc<Cell<bool>>) -> Option<VisiblePopup> {
        let count = self.0.get()?;
        self.0.set(Some(count + 1));
        owner_changed.set(true);
        Some(VisiblePopup {
            source: self.clone(),
            owner_changed: owner_changed.clone(),
        })
    }

    pub(crate) fn matches(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Held by the runtime entry, independently of its native focus or queued
/// results. Bulk teardown and replacement release it just like a normal close.
pub(crate) struct VisiblePopup {
    source: PopupSourceId,
    owner_changed: Rc<Cell<bool>>,
}

impl Drop for VisiblePopup {
    fn drop(&mut self) {
        let count = self
            .source
            .0
            .get()
            .expect("a visible popup has an observed opener");
        self.source.0.set(Some(count - 1));
        self.owner_changed.set(true);
    }
}

impl Default for PopupSourceId {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use crate::widgets::overlays::source::PopupSourceId;
    use std::{cell::Cell, rc::Rc};

    #[test]
    fn a_clone_addresses_the_same_opener_and_new_controls_are_distinct() {
        let opener = PopupSourceId::new();
        assert!(opener.matches(&opener.clone()));
        assert!(!opener.matches(&PopupSourceId::new()));
    }

    #[test]
    fn queued_requests_and_unrelated_sources_do_not_change_expansion() {
        let owner_changed = Rc::new(Cell::new(false));
        let source = PopupSourceId::new();
        assert!(source.visible(&owner_changed).is_none());
        assert!(!owner_changed.get());

        source.observe_expansion();
        let queued = source.clone();
        assert_eq!(queued.expanded(), Some(false));
        let opening = queued.visible(&owner_changed).unwrap();
        source.observe_expansion();
        assert_eq!(source.expanded(), Some(true));

        // An old guard must never collapse a replacement that is still live.
        let replacement = source.visible(&owner_changed).unwrap();
        drop(opening);
        assert_eq!(source.expanded(), Some(true));
        drop(replacement);
        assert_eq!(source.expanded(), Some(false));
    }
}
