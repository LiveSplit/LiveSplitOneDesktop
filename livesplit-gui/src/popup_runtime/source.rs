//! Stable identity for matching popup open/close requests across window replacement.
//!
//! Clones share identity; constructing a new value creates a different identity. This
//! type owns no native window and does not decide when a popup should close.

use std::rc::Rc;

#[derive(Clone, Debug)]
pub struct PopupSourceId(Rc<()>);

impl PopupSourceId {
    pub fn new() -> Self {
        Self(Rc::new(()))
    }

    pub(crate) fn matches(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Default for PopupSourceId {
    fn default() -> Self {
        Self::new()
    }
}
