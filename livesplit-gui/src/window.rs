//! The GUI's view of a native window: its identity, the handle content
//! receives with events, the requests content may make of it, and the
//! vocabulary applications describe their windows with.
//!
//! This module owns the backend-neutral window vocabulary. It deliberately
//! exposes only what widgets and applications need (identity, scale, size and
//! the start of a move or resize), not window management, which belongs to the
//! runner and its windowing backend. [`Window`] is selected from the active
//! backend; callers use it only on the UI thread and only for the duration of
//! the event or callback that lent it. Backends translate the descriptive types
//! (level, buttons, theme, icon) when they create or update a native window.

pub use crate::platform::winit::window::Window;

use crate::{GuiResult, input::CursorIcon};
use std::{io, sync::Arc};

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

/// Where a window stacks relative to other applications' windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WindowLevel {
    #[default]
    Normal,
    /// Above ordinary windows, as for an always-on-top timer.
    AlwaysOnTop,
}

/// The light or dark variant of native window chrome (title bars, materials
/// behind popups), as the system reports it or a window requests it. Content
/// colors are chosen separately through `theme::Appearance`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowTheme {
    Light,
    Dark,
}

bitflags::bitflags! {
    /// The title bar buttons a window enables, where the platform has them.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct WindowButtons: u8 {
        const CLOSE = 1 << 0;
        const MINIMIZE = 1 << 1;
        const MAXIMIZE = 1 << 2;
    }
}

impl Default for WindowButtons {
    fn default() -> Self {
        Self::all()
    }
}

/// A window's icon, shown in its title bar and task switcher.
///
/// Cloning shares the image, so applications can cache one icon and hand it
/// to every window definition without copying pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowIcon(Arc<IconSource>);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum IconSource {
    Rgba {
        rgba: Box<[u8]>,
        width: u32,
        height: u32,
    },
    Resource(u16),
}

/// Bytes per pixel of RGBA icon data: one byte each for red, green, blue and
/// alpha.
const RGBA_BYTES_PER_PIXEL: usize = 4;

impl WindowIcon {
    /// An icon from straight (not premultiplied) RGBA pixels, row by row from
    /// the top. Fails when the data does not hold exactly `width` by `height`
    /// pixels.
    pub fn from_rgba(rgba: Vec<u8>, width: u32, height: u32) -> GuiResult<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(RGBA_BYTES_PER_PIXEL));

        if expected != Some(rgba.len()) {
            return Err(io::Error::other(format!(
                "a {width}x{height} RGBA icon needs {expected:?} bytes, not {}",
                rgba.len()
            ))
            .into());
        }

        Ok(Self(Arc::new(IconSource::Rgba {
            rgba: rgba.into_boxed_slice(),
            width,
            height,
        })))
    }

    /// The icon resource with this ordinal in the executable. Only Windows
    /// executables carry icon resources; backends elsewhere show no icon.
    pub fn from_resource(ordinal: u16) -> Self {
        Self(Arc::new(IconSource::Resource(ordinal)))
    }

    pub(crate) fn source(&self) -> &IconSource {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_icons_need_exactly_one_pixel_per_position() {
        assert!(WindowIcon::from_rgba(vec![0; 2 * 3 * 4], 2, 3).is_ok());
        assert!(WindowIcon::from_rgba(vec![0; 2 * 3 * 4 - 1], 2, 3).is_err());
        assert!(WindowIcon::from_rgba(vec![0; 4], u32::MAX, u32::MAX).is_err());
    }
}
