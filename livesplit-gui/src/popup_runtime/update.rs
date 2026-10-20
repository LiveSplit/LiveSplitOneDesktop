//! Popup-local redraw and closure requests consumed by the application runner.
//!
//! These intents only describe requests; they neither perform native effects
//! nor define hierarchy ordering. Callers must apply them at the runner's
//! command and focus-resolution boundaries.

/// Extent of a requested close, resolved against the runner's live hierarchy.
///
/// Keep this as one value: including ancestors is meaningful only when closing.
/// It is local intent rather than a native effect; the runner may defer a blur
/// request and discard it when interaction remains within the same hierarchy.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum PopupClose {
    /// Retain the popup; independent redraw requests may still need processing.
    #[default]
    None,
    /// Remove the requested popup and its descendants, retaining its ancestors.
    Subtree,
    /// Remove the root of the requested popup's hierarchy and all descendants.
    Hierarchy,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PopupUpdate {
    pub result: Option<crate::PopupValue>,
    pub redraw_popup: bool,
    pub redraw_owner: bool,
    pub close: PopupClose,
}

impl PopupUpdate {
    /// Publish one bounded result; hover, dismissal and redraw alone publish none.
    pub const fn with_result(mut self, result: crate::PopupValue) -> Self {
        self.result = Some(result);
        self
    }

    pub const fn none() -> Self {
        Self {
            result: None,
            redraw_popup: false,
            redraw_owner: false,
            close: PopupClose::None,
        }
    }

    pub const fn redraw_popup() -> Self {
        Self {
            result: None,
            redraw_popup: true,
            redraw_owner: false,
            close: PopupClose::None,
        }
    }

    pub const fn close() -> Self {
        Self {
            result: None,
            redraw_popup: false,
            redraw_owner: false,
            close: PopupClose::Subtree,
        }
    }

    pub const fn close_with_owner_redraw() -> Self {
        Self {
            result: None,
            redraw_popup: false,
            redraw_owner: true,
            close: PopupClose::Subtree,
        }
    }

    pub const fn close_hierarchy() -> Self {
        Self {
            result: None,
            redraw_popup: false,
            redraw_owner: false,
            close: PopupClose::Hierarchy,
        }
    }

    pub const fn close_hierarchy_with_owner_redraw() -> Self {
        Self {
            result: None,
            redraw_popup: false,
            redraw_owner: true,
            close: PopupClose::Hierarchy,
        }
    }

    /// Whether this update can enter deferred blur resolution. Redraw requests
    /// are independent and never imply closure, including owner reconciliation.
    pub const fn should_close(self) -> bool {
        !matches!(self.close, PopupClose::None)
    }
}

impl From<bool> for PopupUpdate {
    fn from(redraw_popup: bool) -> Self {
        if redraw_popup {
            Self::redraw_popup()
        } else {
            Self::none()
        }
    }
}
