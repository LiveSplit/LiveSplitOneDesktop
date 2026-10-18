//! Public GUI contracts and module selection for widgets, runtime and rendering.
//!
//! Native resources belong to their implementation modules; callers uphold each
//! public handle's UI-thread and ownership contract rather than accessing internals.

pub mod accessibility;
mod application;
mod background;
pub use background::{BackgroundExecutor, BackgroundTask};
mod drawing;
mod error;
pub use error::GuiResult;
mod frame;
pub use frame::FrameRequest;
pub mod icons;
mod platform;
mod popup_runtime;
mod presentation;
mod render_primitives;
mod rendering;
pub mod text_input;
mod text_layout;
pub mod theme;
mod wake;
pub mod widgets;

pub use accessibility::{AccessibilityBuilder, AccessibilityTreeState};
pub use accesskit;
pub use application::{
    Application, ImeCursorArea, WindowDefinition, WindowKey, request_runtime_wake, run_application,
    shared_font_manager,
};
pub use popup_runtime::PopupSourceId;
pub use skia_safe;
pub use text_layout::shared_font_collection;
pub use winit;

pub fn command_modifier_active(modifiers: winit::keyboard::ModifiersState) -> bool {
    // Shortcut handling and additive-selection gestures should follow the
    // platform's primary command key instead of sprinkling ad hoc
    // Ctrl-or-Super checks throughout the codebase. macOS conventionally uses
    // Command for these interactions, while Windows and Linux use Control.
    // Centralizing that policy keeps the app's editing behavior consistent.
    #[cfg(target_os = "macos")]
    {
        // Winit's Meta modifier represents Command on macOS.
        modifiers.meta_key()
    }

    #[cfg(not(target_os = "macos"))]
    {
        modifiers.control_key()
    }
}

pub(crate) fn window_surface_screen_position(
    window: &dyn winit::window::Window,
) -> winit::dpi::PhysicalPosition<i32> {
    // Popup anchors are relative to the drawable surface, not the window frame.
    // Using the outer origin shifts menus and tooltips by the decoration size.
    // On Windows, ask the native client area directly to avoid depending on the
    // affected winit versions' conversion between client and window coordinates.
    // FIXME: https://github.com/rust-windowing/winit/issues/4566
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::ClientToScreen};
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        if let Some(hwnd) = window
            .window_handle()
            .ok()
            .and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
                _ => None,
            })
        {
            let mut point = POINT { x: 0, y: 0 };
            if unsafe { ClientToScreen(hwnd as _, &mut point) } != 0 {
                return winit::dpi::PhysicalPosition::new(point.x, point.y);
            }
        }
    }

    let surface_position = window.surface_position();
    if let Ok(outer_position) = window.outer_position() {
        winit::dpi::PhysicalPosition::new(
            outer_position.x + surface_position.x,
            outer_position.y + surface_position.y,
        )
    } else {
        surface_position
    }
}
