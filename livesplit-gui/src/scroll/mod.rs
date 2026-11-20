//! Shared scrolling intentions and pure bounds/reveal geometry.
//!
//! Keyboard interpretation, widget interaction and native resources belong to
//! their respective owners; `binding` connects a viewport to its window's
//! native scroll host where the platform has one. Callers supply synchronized
//! content bounds and the last successful layout origin in the same logical
//! coordinate space.

mod binding;
mod geometry;
mod glide;
pub(crate) mod scrollbar;

use crate::graphics::Rect;
pub(crate) use binding::Binding;
pub use binding::Frame;
pub(crate) use geometry::{Axis, request_offset, visible_offset};
pub(crate) use glide::Glide;

/// A focused child's vertical scrolling intention, in logical window space.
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

/// Scroll-only intentions never reposition a text field's caret or selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    DocumentStart,
    DocumentEnd,
    PageUp,
    PageDown,
}
