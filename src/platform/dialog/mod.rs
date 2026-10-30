//! Dialog-button presentation policy, independent of labels and responses.
//!
//! Backends choose visual order; callers retain original response indices and
//! default/cancel meaning. Reordering must never reorder workflow continuations.

#[cfg(any(not(target_os = "macos"), test))]
mod conventional;
#[cfg(any(target_os = "macos", test))]
mod macos;

#[cfg(not(target_os = "macos"))]
pub use conventional::BUTTON_ORDER;
#[cfg(target_os = "macos")]
pub use macos::BUTTON_ORDER;

/// Placement of the configured default relative to the other dialog actions.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonOrder {
    Declared,
    DefaultLast,
}

impl ButtonOrder {
    /// Return original indices in visual order, retaining secondary actions in
    /// their declared order. An absent or out-of-range response is not inserted;
    /// a single acknowledgement can be both default and cancel without duplication.
    pub fn indices(
        self,
        count: usize,
        default: usize,
        cancel: Option<usize>,
    ) -> impl Iterator<Item = usize> {
        let (default, cancel) = if self == Self::Declared {
            (None, None)
        } else {
            let default = (default < count).then_some(default);
            let cancel = cancel.filter(|index| *index < count && Some(*index) != default);
            (default, cancel)
        };

        // Work only while constructing chrome, without copying actions or
        // allocating another list. Button identity remains its original index.
        (0..count)
            .filter(move |index| Some(*index) != default && Some(*index) != cancel)
            .chain(cancel)
            .chain(default)
    }

    /// Order a confirm/cancel pair without cloning either widget or its state.
    pub fn pair<T>(self, confirm: T, cancel: T) -> [T; 2] {
        if self == Self::DefaultLast {
            [cancel, confirm]
        } else {
            [confirm, cancel]
        }
    }

    /// Message dialogs initially focus the default at the trailing end on macOS.
    /// Other platforms retain their existing first-button focus convention.
    pub fn focuses_last(self) -> bool {
        self == Self::DefaultLast
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_orders_preserve_response_identity_and_optional_actions() {
        assert_eq!(
            conventional::BUTTON_ORDER
                .indices(3, 0, Some(2))
                .collect::<Vec<_>>(),
            [0, 1, 2]
        );

        assert_eq!(
            macos::BUTTON_ORDER
                .indices(3, 0, Some(2))
                .collect::<Vec<_>>(),
            [1, 2, 0]
        );

        assert_eq!(
            macos::BUTTON_ORDER
                .indices(3, 1, Some(2))
                .collect::<Vec<_>>(),
            [0, 2, 1]
        );

        assert_eq!(
            macos::BUTTON_ORDER.indices(2, 0, None).collect::<Vec<_>>(),
            [1, 0]
        );

        for order in [conventional::BUTTON_ORDER, macos::BUTTON_ORDER] {
            assert_eq!(order.indices(1, 0, Some(0)).collect::<Vec<_>>(), [0]);
            assert!(order.indices(0, 0, None).next().is_none());
            assert_eq!(order.indices(2, 4, Some(4)).collect::<Vec<_>>(), [0, 1]);
        }

        assert_eq!(
            conventional::BUTTON_ORDER.pair("confirm", "cancel"),
            ["confirm", "cancel"]
        );

        assert_eq!(
            macos::BUTTON_ORDER.pair("confirm", "cancel"),
            ["cancel", "confirm"]
        );
    }
}
