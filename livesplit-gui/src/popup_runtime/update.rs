//! Popup-local redraw and closure requests consumed by the application runner.
//!
//! These flags preserve the existing protocol; they neither perform native effects
//! nor define hierarchy ordering. Callers must apply them at the runner's existing
//! command and focus-resolution boundaries.

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PopupUpdate {
    pub redraw_popup: bool,
    pub redraw_owner: bool,
    pub should_close: bool,
    pub close_ancestors: bool,
}

impl PopupUpdate {
    pub const fn none() -> Self {
        Self {
            redraw_popup: false,
            redraw_owner: false,
            should_close: false,
            close_ancestors: false,
        }
    }

    pub const fn redraw_popup() -> Self {
        Self {
            redraw_popup: true,
            redraw_owner: false,
            should_close: false,
            close_ancestors: false,
        }
    }

    pub const fn close() -> Self {
        Self {
            redraw_popup: false,
            redraw_owner: false,
            should_close: true,
            close_ancestors: false,
        }
    }

    pub const fn close_with_owner_redraw() -> Self {
        Self {
            redraw_popup: false,
            redraw_owner: true,
            should_close: true,
            close_ancestors: false,
        }
    }

    pub const fn close_hierarchy() -> Self {
        Self {
            redraw_popup: false,
            redraw_owner: false,
            should_close: true,
            close_ancestors: true,
        }
    }

    pub const fn close_hierarchy_with_owner_redraw() -> Self {
        Self {
            redraw_popup: false,
            redraw_owner: true,
            should_close: true,
            close_ancestors: true,
        }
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
