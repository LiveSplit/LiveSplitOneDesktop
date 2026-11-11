//! The contract every windowing backend implements for the runner and the
//! platform services.
//!
//! The backend is selected at compile time as `platform::backend` (winit
//! everywhere today); the runner and the services name its concrete types and
//! call them through these traits, so the compiler checks each backend against
//! the same contract without dynamic dispatch. This module owns only the
//! contract. It deliberately does not own window management policy (the
//! runner's) or anything OS-specific (each OS's platform module's).
//!
//! Every method must be called on the UI thread that owns the event loop.
//! Native windows are reference counted; the runner's window state owns the
//! strong references that keep a window open, and other holders must release
//! theirs before the runner tears the window down.

use crate::{
    GuiResult, WindowId, WindowLevel, WindowTheme, input::CursorIcon, window::ResizeDirection,
};
use dpi::{PhysicalPosition, PhysicalSize, Size};
use raw_window_handle::HasWindowHandle;

/// A native window as the runner and platform services use it.
///
/// Cloning shares the same native window. The raw handle lets OS-specific
/// services reach the window directly (an HWND on Windows); they must not
/// depend on the backend's own window type, so a native backend can replace
/// it. Methods mirror the requests the runner makes; queries the platform
/// cannot answer return `None`.
pub(crate) trait NativeWindowOps: HasWindowHandle + Clone {
    fn id(&self) -> WindowId;

    /// Physical pixels per logical pixel.
    fn scale_factor(&self) -> f64;

    /// The drawable area's size in physical pixels, excluding decorations.
    fn surface_size(&self) -> PhysicalSize<u32>;

    /// Ask for a new drawable size. Returns the size when the platform applied
    /// it at once; otherwise a resize event follows (or never comes, if the
    /// platform refused).
    fn request_surface_size(&self, size: Size) -> Option<PhysicalSize<u32>>;

    /// The drawable area's origin relative to the outer window's origin.
    fn surface_position(&self) -> PhysicalPosition<i32>;

    /// The outer window's screen position, where the platform exposes one
    /// (Wayland does not).
    fn outer_position(&self) -> Option<PhysicalPosition<i32>>;

    fn set_outer_position(&self, position: PhysicalPosition<i32>);

    /// The outer window's size, including decorations.
    fn outer_size(&self) -> PhysicalSize<u32>;

    /// The position and size of the monitor showing the window, if known.
    fn monitor_bounds(&self) -> Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>;

    /// Only Windows presenters choose window styles from this, so only
    /// Windows backends provide it.
    #[cfg(target_os = "windows")]
    fn is_decorated(&self) -> bool;

    fn title(&self) -> String;

    fn set_title(&self, title: &str);

    /// None follows the system theme.
    fn set_theme(&self, theme: Option<WindowTheme>);

    fn set_window_level(&self, level: WindowLevel);

    fn set_visible(&self, visible: bool);

    fn is_minimized(&self) -> Option<bool>;

    fn has_focus(&self) -> bool;

    /// Whether the window accepts user input. Owners of an open modal dialog
    /// are disabled; only Windows has per-window input enabling, so only
    /// Windows backends provide it, and elsewhere the runner's event routing
    /// alone enforces modality.
    #[cfg(target_os = "windows")]
    fn set_input_enabled(&self, enabled: bool);

    /// Bring the window to the front and give it keyboard focus.
    fn focus_window(&self);

    fn set_cursor(&self, cursor: CursorIcon);

    /// Ask for a redraw event. Several requests before it arrives coalesce.
    fn request_redraw(&self);

    /// Tell the backend a frame is about to be presented, right before the
    /// presenter submits it, so it can pace the next redraw event.
    fn pre_present_notify(&self);

    /// Let the user move the window with the pointer button pressed now.
    fn drag_window(&self) -> GuiResult<()>;

    /// Let the user resize the window from `direction` with the pointer
    /// button pressed now.
    fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()>;
}
