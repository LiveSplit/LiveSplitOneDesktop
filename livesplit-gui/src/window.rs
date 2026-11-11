//! The GUI's view of a native window: its identity, the handle content
//! receives with events, and the requests content may make of it.
//!
//! This module owns the backend-neutral window vocabulary. It deliberately
//! exposes only what widgets and applications need (identity, scale, size and
//! the start of a move or resize), not window management, which belongs to the
//! runner and its windowing backend. [`Window`] is selected from the active
//! backend; callers use it only on the UI thread and only for the duration of
//! the event or callback that lent it.

pub use crate::platform::winit::window::Window;

use crate::input::CursorIcon;

/// Identifies one native window, including popups, for as long as it exists.
///
/// Identifiers come from the windowing backend and may be reused after a window
/// closes, so content must not retain them beyond the window's lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(usize);

impl WindowId {
    /// Wrap a backend's raw identifier. Only backends (and tests that need
    /// distinct stand-ins) create identifiers; content receives them.
    pub(crate) const fn from_raw(id: usize) -> Self {
        Self(id)
    }

    /// The backend's raw identifier. Only desktop tests need it, to address
    /// winit's events to a window the runner names by this identifier.
    #[cfg(test)]
    pub(crate) const fn into_raw(self) -> usize {
        self.0
    }
}

/// The edge or corner a window is resized from, for
/// [`Window::drag_resize_window`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResizeDirection {
    East,
    North,
    NorthEast,
    NorthWest,
    South,
    SouthEast,
    SouthWest,
    West,
}

/// The pointer shape that shows a resize from this edge or corner.
impl From<ResizeDirection> for CursorIcon {
    fn from(direction: ResizeDirection) -> Self {
        match direction {
            ResizeDirection::East => CursorIcon::EResize,
            ResizeDirection::North => CursorIcon::NResize,
            ResizeDirection::NorthEast => CursorIcon::NeResize,
            ResizeDirection::NorthWest => CursorIcon::NwResize,
            ResizeDirection::South => CursorIcon::SResize,
            ResizeDirection::SouthEast => CursorIcon::SeResize,
            ResizeDirection::SouthWest => CursorIcon::SwResize,
            ResizeDirection::West => CursorIcon::WResize,
        }
    }
}
