//! Scroll intentions, bounds and momentum in logical coordinates. Viewports own mounting and painting.

mod geometry;
mod glide;
pub(crate) mod wheel;

use crate::graphics::Rect;
pub(crate) use geometry::{Axis, request_offset, visible_document_offset, visible_offset};
pub(crate) use glide::Glide;

/// A focused child's scrolling intention, in logical window space.
/// The nearest viewport consumes it. Revealing a freshly moved caret does not
/// require a paint or a second query through potentially stale focus geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Request {
    To(Target),
    /// Move by a logical vertical distance, then reveal the supplied caret.
    /// `rect` uses the most recent layout's coordinates; viewports compensate
    /// for all clamped movement since then, including commands before a paint.
    /// Zero distance only reveals the caret.
    ByAndReveal {
        delta: f32,
        rect: Rect,
    },
}

impl Request {
    /// Only left/right line steps scroll horizontally. Caret rectangles and
    /// document/page destinations address the vertical reading direction.
    pub(crate) fn is_horizontal(self) -> bool {
        matches!(self, Self::To(Target::LineLeft | Target::LineRight))
    }
}

/// Scroll-only intentions never reposition a text field's caret or selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    DocumentStart,
    DocumentEnd,
    LineUp,
    LineDown,
    LineLeft,
    LineRight,
    PageUp,
    PageDown,
}
