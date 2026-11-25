//! Windowless opening/input sequences and content-versus-policy precedence.
//!
//! Inputs are already classified by the caller; no fixture creates a window,
//! clipboard or native handle. Close requests are observed without performing
//! them, because traversal, deferral and native lifetime belong to the runner.

use crate::popup::{PopupClose, focus::*};

fn effects(update: PopupUpdate) -> (bool, bool, PopupClose) {
    (update.redraw_popup, update.redraw_owner, update.close)
}

#[test]
fn owner_keyboard_popups_are_interactive_without_a_native_focus_handoff() {
    for event in [
        OwnerInput::FocusLost,
        OwnerInput::MousePress,
        OwnerInput::TextComposition,
    ] {
        let mut focus = PopupFocus::OwnerKeyboard;
        focus.observe_opened(PopupOpeningFocus::AwaitOwnerBlur);
        focus.observe_opened(PopupOpeningFocus::TrackOwner);

        assert!(!focus.wants_focus());
        assert!(focus.accepts_owner_input() && focus.retains_owner_focus());
        assert_eq!(focus.handle_owner_input(event).close, PopupClose::Hierarchy);
    }
}

#[test]
fn owner_click_and_local_focus_do_not_consume_or_rearm_opening_handoff() {
    for (policy, click, later_blur, local_blur) in [
        (
            PopupFocusPolicy::ContentManaged,
            PopupClose::Hierarchy,
            PopupClose::Hierarchy,
            PopupClose::None,
        ),
        (
            PopupFocusPolicy::CloseOnBlur,
            PopupClose::Hierarchy,
            PopupClose::Hierarchy,
            PopupClose::Subtree,
        ),
        (
            PopupFocusPolicy::Submenu,
            PopupClose::Subtree,
            PopupClose::None,
            PopupClose::None,
        ),
    ] {
        let mut focus = PopupFocus::active(policy);
        assert!(focus.wants_focus());
        focus.observe_opened(PopupOpeningFocus::AwaitOwnerBlur);

        assert_eq!(
            effects(focus.handle_owner_input(OwnerInput::MousePress)),
            (false, false, click),
            "{policy:?}"
        );

        assert_eq!(
            effects(focus.after_content_focus(true, PopupUpdate::none())),
            (false, false, PopupClose::None),
            "{policy:?}"
        );

        // Local blur can produce its own close request, but it cannot stand in
        // for the owner's first blur or consume the opening handoff.
        assert_eq!(
            effects(focus.after_content_focus(false, PopupUpdate::none())),
            (false, false, local_blur),
            "{policy:?}"
        );

        assert_eq!(focus, PopupFocus::AwaitingOwnerBlur(policy));

        assert_eq!(
            effects(focus.handle_owner_input(OwnerInput::FocusLost)),
            (false, false, PopupClose::None),
            "{policy:?}"
        );

        assert_eq!(focus, PopupFocus::TrackingOwner(policy));
        focus.observe_opened(PopupOpeningFocus::AwaitOwnerBlur);
        focus.observe_opened(PopupOpeningFocus::TrackOwner);
        focus.observe_opened(PopupOpeningFocus::AwaitOwnerBlur);
        assert_eq!(focus, PopupFocus::TrackingOwner(policy));

        assert_eq!(
            effects(focus.handle_owner_input(OwnerInput::FocusLost)),
            (false, false, later_blur),
            "{policy:?}"
        );
    }
}

#[test]
fn local_blur_fallback_preserves_claimed_closes_and_their_redraws() {
    // Both content redraw bits deliberately start set. An unclaimed local blur
    // keeps the plain-close fallback, whereas a close already chosen
    // by content must retain its redraws and scope without policy replacement.
    for focus in [
        PopupFocus::AwaitingOwnerBlur(PopupFocusPolicy::CloseOnBlur),
        PopupFocus::TrackingOwner(PopupFocusPolicy::CloseOnBlur),
    ] {
        for (focused, close, expected) in [
            (true, PopupClose::None, (true, true, PopupClose::None)),
            (false, PopupClose::None, (false, false, PopupClose::Subtree)),
            (
                false,
                PopupClose::Subtree,
                (true, true, PopupClose::Subtree),
            ),
            (
                false,
                PopupClose::Hierarchy,
                (true, true, PopupClose::Hierarchy),
            ),
        ] {
            let update = PopupUpdate {
                result: None,
                redraw_popup: true,
                redraw_owner: true,
                close,
            };

            assert_eq!(
                effects(focus.after_content_focus(focused, update)),
                expected,
                "{focus:?}, focused={focused}, {close:?}"
            );
        }
    }

    for focus in [
        PopupFocus::Passive,
        PopupFocus::AwaitingOwnerBlur(PopupFocusPolicy::ContentManaged),
        PopupFocus::TrackingOwner(PopupFocusPolicy::ContentManaged),
        PopupFocus::AwaitingOwnerBlur(PopupFocusPolicy::Submenu),
        PopupFocus::TrackingOwner(PopupFocusPolicy::Submenu),
    ] {
        for close in [PopupClose::None, PopupClose::Subtree, PopupClose::Hierarchy] {
            let update = PopupUpdate {
                result: None,
                redraw_popup: true,
                redraw_owner: true,
                close,
            };

            assert_eq!(
                effects(focus.after_content_focus(false, update)),
                (true, true, close),
                "{focus:?}, {close:?}"
            );
        }
    }
}

#[test]
fn grabbed_menus_survive_submenu_focus_transfers_and_keep_owner_click_policy() {
    for (policy, on_press) in [
        (PopupFocusPolicy::ContentManaged, PopupClose::Hierarchy),
        (PopupFocusPolicy::Submenu, PopupClose::Subtree),
        (PopupFocusPolicy::CloseOnBlur, PopupClose::Hierarchy),
    ] {
        let mut focus = PopupFocus::active(policy);
        focus.observe_opened(PopupOpeningFocus::NativeGrab);
        assert!(focus.wants_focus());
        for _ in 0..2 {
            assert_eq!(
                effects(focus.handle_owner_input(OwnerInput::FocusLost)),
                (false, false, PopupClose::None)
            );
            let blur = PopupUpdate {
                redraw_popup: true,
                ..PopupUpdate::close_hierarchy()
            };
            assert_eq!(
                effects(focus.after_content_focus(false, blur)),
                (true, false, PopupClose::None)
            );
        }
        assert_eq!(
            focus.handle_owner_input(OwnerInput::MousePress).close,
            on_press
        );
    }
}
