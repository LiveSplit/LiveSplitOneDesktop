//! Popup opening handoff and local/owner dismissal decisions.
//!
//! The window layer translates input and supplies the backend's opening observation.
//! This module owns no native handles, windows, queues or hierarchy traversal. Its
//! updates are requests: the runner still defers blur and queries live interaction
//! before closing anything. Content focus callbacks must run before fallback policy.

use crate::{
    host::window::anchor::PopupOpeningFocus,
    popup::{PopupClose, PopupUpdate},
};

#[cfg(test)]
mod tests;

/// Dismissal policy for focusable content; passive content has no such policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PopupFocusPolicy {
    /// Content handles local focus; owner blur/click requests hierarchy closure.
    ContentManaged,
    /// Unclaimed local blur closes the subtree; owner input closes the hierarchy.
    CloseOnBlur,
    /// The owner is another popup: ignore its blur and close only on its click.
    Submenu,
}

/// Only owner inputs that participate in dismissal. Focus gain, mouse release and
/// non-mouse input cannot consume the opening handoff and stay in the window layer.
#[derive(Clone, Copy, Debug)]
pub(crate) enum OwnerInput {
    FocusLost,
    MousePress,
    TextComposition,
}

/// Showing a focusable popup can blur its owner once as part of the initial
/// focus handoff into the popup hierarchy. Ignore that first owner blur so
/// the popup does not close immediately after opening.
///
/// Passive content cannot carry an active policy. Once the handoff is consumed or
/// bypassed by a backend observation, it cannot be rearmed by another observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PopupFocus {
    Passive,
    /// An editable combo keeps its native IME client and keyboard focus in the
    /// owner. It still participates in modal list routing and owner dismissal.
    OwnerKeyboard,
    AwaitingOwnerBlur(PopupFocusPolicy),
    TrackingOwner(PopupFocusPolicy),
    /// While a native grab is in effect a gap in keyboard focus is expected
    /// when a submenu is unmapped. Only the compositor can observe its end.
    NativeGrab(PopupFocusPolicy),
}

impl PopupFocus {
    pub(crate) const fn active(policy: PopupFocusPolicy) -> Self {
        Self::AwaitingOwnerBlur(policy)
    }

    pub(crate) fn wants_focus(self) -> bool {
        matches!(
            self,
            Self::AwaitingOwnerBlur(_) | Self::TrackingOwner(_) | Self::NativeGrab(_)
        )
    }

    pub(crate) fn accepts_owner_input(self) -> bool {
        !matches!(self, Self::Passive)
    }

    pub(crate) fn retains_owner_focus(self) -> bool {
        matches!(self, Self::OwnerKeyboard)
    }

    /// Only an active popup awaiting its opening handoff can adopt the observed
    /// policy. Re-observing an already tracked owner must not swallow its next blur.
    pub(crate) fn observe_opened(&mut self, observation: PopupOpeningFocus) {
        if let Self::AwaitingOwnerBlur(policy) = *self {
            *self = match observation {
                PopupOpeningFocus::AwaitOwnerBlur => return,
                PopupOpeningFocus::TrackOwner => Self::TrackingOwner(policy),
                PopupOpeningFocus::NativeGrab => Self::NativeGrab(policy),
            };
        }
    }

    pub(crate) fn handle_owner_input(&mut self, input: OwnerInput) -> PopupUpdate {
        let policy = match *self {
            Self::Passive => return PopupUpdate::none(),
            Self::NativeGrab(_) if matches!(input, OwnerInput::FocusLost) => {
                return PopupUpdate::none();
            }
            Self::OwnerKeyboard => return PopupUpdate::close_hierarchy(),
            Self::AwaitingOwnerBlur(policy) if matches!(input, OwnerInput::FocusLost) => {
                *self = Self::TrackingOwner(policy);
                return PopupUpdate::none();
            }
            Self::AwaitingOwnerBlur(policy)
            | Self::TrackingOwner(policy)
            | Self::NativeGrab(policy) => policy,
        };

        match (policy, input) {
            (_, OwnerInput::TextComposition) => PopupUpdate::none(),
            // A top-level menu losing its real owner is equivalent to the whole menu
            // hierarchy losing the app's focus. Submenus intentionally ignore owner
            // blur here because their "owner" is just another popup in the same chain.
            (PopupFocusPolicy::Submenu, OwnerInput::FocusLost) => PopupUpdate::none(),
            (PopupFocusPolicy::Submenu, OwnerInput::MousePress) => PopupUpdate::close(),
            (
                PopupFocusPolicy::ContentManaged | PopupFocusPolicy::CloseOnBlur,
                OwnerInput::FocusLost | OwnerInput::MousePress,
            ) => PopupUpdate::close_hierarchy(),
        }
    }

    /// Apply dismissal policy after content has seen the focus change. A native
    /// grab leaves closure to the compositor while preserving content effects.
    pub(crate) fn after_content_focus(self, focused: bool, update: PopupUpdate) -> PopupUpdate {
        if !focused && matches!(self, Self::NativeGrab(_)) {
            // Content still observes the blur (e.g. hiding row help). Preserve
            // its effects while leaving dismissal to the native close event.
            return PopupUpdate {
                close: PopupClose::None,
                ..update
            };
        }

        if !focused
            && !update.should_close()
            && matches!(
                self,
                Self::AwaitingOwnerBlur(PopupFocusPolicy::CloseOnBlur)
                    | Self::TrackingOwner(PopupFocusPolicy::CloseOnBlur)
            )
        {
            // These popups do not have their own hierarchy management the way menus do,
            // so a plain blur should close them directly.
            PopupUpdate::close()
        } else {
            update
        }
    }
}
