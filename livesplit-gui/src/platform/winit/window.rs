//! The winit backend's window handle, as content and the runner hold it.
//!
//! [`Window`] wraps winit's window so that widgets, popups and applications
//! never name winit. It owns a strong reference to the native window but no
//! other state; the runner's window state owns its lifetime, and every clone
//! must be dropped before the runner tears the native window down. All methods
//! must be called on the UI thread.

use crate::{
    GuiResult,
    platform::{popup::PopupHandle, popup::popup_owner, popup::popup_window_handle, window},
    window::{ResizeDirection, WindowId},
};
use dpi::{PhysicalPosition, PhysicalSize};
use std::rc::Rc;
use winit::window as native;

/// A native window lent to content for one event or callback.
#[derive(Clone)]
pub struct Window {
    native: Rc<dyn native::Window>,
}

impl Window {
    pub(crate) fn new(native: Rc<dyn native::Window>) -> Self {
        Self { native }
    }

    /// The winit window, for the runner and the platform layer only. Content
    /// uses the methods below instead.
    pub(crate) fn native(&self) -> &Rc<dyn native::Window> {
        &self.native
    }

    /// The title, for accessibility. Content sets titles through its window
    /// definition rather than here.
    pub(crate) fn title(&self) -> String {
        self.native.title()
    }

    pub fn id(&self) -> WindowId {
        window_id(self.native.id())
    }

    /// Physical pixels per logical pixel.
    pub fn scale_factor(&self) -> f64 {
        self.native.scale_factor()
    }

    /// The drawable area's size in physical pixels, excluding decorations.
    pub fn surface_size(&self) -> PhysicalSize<u32> {
        self.native.surface_size()
    }

    /// Let the user move the window with the pointer button that is pressed
    /// right now. Call it only while handling that press.
    pub fn drag_window(&self) -> GuiResult<()> {
        Ok(self.native.drag_window()?)
    }

    /// Let the user resize the window from `direction` with the pointer button
    /// that is pressed right now. Call it only while handling that press.
    pub fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()> {
        Ok(self
            .native
            .drag_resize_window(resize_direction(direction))?)
    }

    /// The screen position of the drawable area's origin, where popup anchors
    /// are measured from.
    pub(crate) fn surface_screen_position(&self) -> PhysicalPosition<i32> {
        window::window_surface_screen_position(self.native.as_ref())
    }

    /// The position and size of the monitor showing the window, if known.
    pub(crate) fn monitor_bounds(&self) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)> {
        let monitor = self.native.current_monitor()?;
        Some((monitor.position()?, monitor.current_video_mode()?.size()))
    }

    /// The native owner token popups opened from this window carry.
    pub(crate) fn popup_owner(&self) -> Option<PopupHandle> {
        popup_owner(self.native.as_ref())
    }

    /// The backend-selected owner token for menus; see `platform::popup`.
    pub(crate) fn popup_window_handle(&self) -> Option<PopupHandle> {
        popup_window_handle(self.native.as_ref())
    }
}

/// Translate winit's identifier. Raw values pass through unchanged, so the
/// same window always maps to the same identifier.
pub(crate) fn window_id(id: native::WindowId) -> WindowId {
    WindowId::from_raw(id.into_raw())
}

/// The inverse of [`window_id`], for desktop tests that deliver winit's events
/// to windows the runner names by the GUI's identifier.
#[cfg(test)]
pub(crate) fn native_window_id(id: WindowId) -> native::WindowId {
    native::WindowId::from_raw(id.into_raw())
}

fn resize_direction(direction: ResizeDirection) -> native::ResizeDirection {
    match direction {
        ResizeDirection::East => native::ResizeDirection::East,
        ResizeDirection::North => native::ResizeDirection::North,
        ResizeDirection::NorthEast => native::ResizeDirection::NorthEast,
        ResizeDirection::NorthWest => native::ResizeDirection::NorthWest,
        ResizeDirection::South => native::ResizeDirection::South,
        ResizeDirection::SouthEast => native::ResizeDirection::SouthEast,
        ResizeDirection::SouthWest => native::ResizeDirection::SouthWest,
        ResizeDirection::West => native::ResizeDirection::West,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_keep_winit_identity() {
        let native = native::WindowId::from_raw(0x5eed);

        assert_eq!(window_id(native), WindowId::from_raw(0x5eed));
        assert_eq!(native_window_id(window_id(native)), native);
        assert_ne!(
            window_id(native),
            window_id(native::WindowId::from_raw(0x5eee))
        );
    }
}
