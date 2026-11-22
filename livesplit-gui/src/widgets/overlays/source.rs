//! Identifies the opening control independently of native focus and popup lifetime.
//! Clone an existing identity for a result or close command addressed to that opener.

use std::rc::Rc;

/// Stable identity shared by one control and the overlay requests it makes.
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

#[cfg(test)]
mod tests {
    use crate::widgets::overlays::source::PopupSourceId;

    #[test]
    fn a_clone_addresses_the_same_opener_and_new_controls_are_distinct() {
        let opener = PopupSourceId::new();
        assert!(opener.matches(&opener.clone()));
        assert!(!opener.matches(&PopupSourceId::new()));
    }
}
