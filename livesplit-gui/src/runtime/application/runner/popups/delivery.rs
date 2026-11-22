//! Orders popup release before owner callbacks that can replace or remove windows.
//!
//! The runner captures an optional target from live hierarchy state. This protocol
//! owns no native resources or routing policy; both effects run on the UI thread,
//! with all hierarchy borrows released before the owner callback starts.

pub(crate) fn close_then_deliver<C, T>(
    context: &mut C,
    target: Option<T>,
    close: impl FnOnce(&mut C),
    deliver: impl FnOnce(&mut C, T) -> bool,
) -> bool {
    // A result may open a modal dialog or remove its owner. Running it while the
    // committing popup is still registered leaves stale focus/ownership state.
    close(context);
    target.is_some_and(|target| deliver(context, target))
}

#[cfg(test)]
mod tests {
    use crate::{PopupValue, runtime::application::runner::popups::delivery::*};

    #[test]
    fn owner_can_replace_its_content_after_release_in_the_same_call() {
        let mut popup_open = true;

        let changed = close_then_deliver(
            &mut popup_open,
            Some(PopupValue::Menu(7)),
            |open| *open = false,
            |open, result| {
                assert!(
                    !*open,
                    "modal-opening commands require the old popup released"
                );

                assert_eq!(result, PopupValue::Menu(7));
                true
            },
        );

        assert!(changed);
    }

    #[test]
    fn dismissal_and_hover_do_not_notify_the_owner() {
        let mut closed = false;
        assert!(!close_then_deliver(
            &mut closed,
            None::<crate::PopupResult>,
            |closed| *closed = true,
            |_, _| panic!("a result-free update must not reconcile owner controls"),
        ));
        assert!(closed);
    }
}
