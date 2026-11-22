//! Snapshot of a field's suggestions and anchor at the instant its owner requests them.
//! The consumer resolves appearance and fonts when it builds the list.

use crate::{Window, graphics::Rect, host::window::anchor::RectAnchor};

/// Plain text suggestions use the same bounded, scrollable list as a dropdown.
/// Capture geometry at the caller; resolve popup colors at preparation. The
/// popup manager resolves native ownership from the opener's window.
pub(crate) struct SuggestionRequest {
    pub items: Vec<String>,
    pub selected: Option<usize>,
    pub anchor: RectAnchor,
}

impl SuggestionRequest {
    pub(crate) fn capture(
        window: &Window,
        items: Vec<String>,
        selected: Option<usize>,
        anchor: Rect,
    ) -> Self {
        let origin = window.surface_screen_position();
        let scale = window.scale_factor();
        Self {
            items,
            selected,
            anchor: RectAnchor::new(anchor, 0.0, origin, scale),
        }
    }
}
