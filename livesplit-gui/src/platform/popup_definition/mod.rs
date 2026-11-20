//! Popup creation attributes, protocol placement and initial native focus policy.
//!
//! Content supplies lazy geometry/focus/role inputs; this module owns no content,
//! window, hierarchy or suppression state. Callers preserve UI-thread creation
//! order and attach native parents separately. Raw handles are classified only;
//! synthetic tokens are safe here but must never reach native parent attachment.
//! This boundary does not establish parent lifetime safety during bulk teardown.

// Popup attributes are winit's; the Win32 backend creates popups itself and
// keeps only the backend-neutral focus policy below.
#[cfg(winit_backend)]
use crate::platform::{
    popup_backend::popup_initially_visible,
    popup_role::{self, PopupRole},
    windowing::PopupAnchor,
};
use raw_window_handle::{HandleError, RawWindowHandle};
#[cfg(winit_backend)]
use winit::{
    dpi::{LogicalPosition, LogicalSize, PhysicalPosition},
    window::{
        WindowAnchor, WindowAttributes, WindowConstraintAdjustment, WindowGravity, WindowLevel,
        WindowPositioner, WindowType,
    },
};

#[cfg(all(test, winit_backend))]
mod tests;

/// Construct attributes before native parent attachment, preserving input laziness.
///
/// Focus and size are queried once in that order. Anchored parents query logical
/// position; other parents query physical position. Only a native X11 build with
/// an X11 parent queries the role. Static callbacks retain the old branch-specific
/// content reads without making the lower platform layer depend on popup content.
#[cfg(winit_backend)]
pub(crate) fn popup_definition_attributes(
    parent_window_handle: Option<RawWindowHandle>,
    wants_focus: impl FnOnce() -> bool,
    logical_size: impl FnOnce() -> LogicalSize<f64>,
    anchor: impl FnOnce() -> PopupAnchor,
    screen_position: impl FnOnce() -> PhysicalPosition<i32>,
    role: impl FnOnce() -> PopupRole,
) -> WindowAttributes {
    let is_wayland_popup = matches!(parent_window_handle, Some(RawWindowHandle::Wayland(_)));
    let is_appkit_popup = matches!(parent_window_handle, Some(RawWindowHandle::AppKit(_)));

    let is_anchored_popup = matches!(
        parent_window_handle,
        Some(RawWindowHandle::Wayland(_) | RawWindowHandle::AppKit(_))
    );

    let attributes = WindowAttributes::default()
        .with_title("")
        .with_decorations(false)
        .with_resizable(false)
        // The previous Wayland fork never requested xdg_popup.grab. New
        // winit versions interpret `active` as a grab request, so opt out
        // there to preserve owner-routed keyboard/IME input (forwarded by
        // Runner) and avoid introducing compositor grab/serial requirements.
        // AppKit creates a non-activating child panel, then explicitly gives
        // interactive content native key focus after setup in show(). This
        // keeps editable popup IME sessions on their own native input view.
        .with_active(wants_focus() && !is_wayland_popup && !is_appkit_popup)
        .with_transparent(true)
        // Wayland maps popup surfaces through the configure lifecycle.
        .with_visible(popup_initially_visible())
        .with_window_level(WindowLevel::AlwaysOnTop)
        .with_surface_size(logical_size());
    let attributes = if is_anchored_popup {
        let anchor = anchor();
        let position = anchor.logical_position();
        let zero = LogicalPosition::new(0.0, 0.0);
        let pixel = LogicalSize::new(1.0, 1.0);
        let (corner, anchor_rect, gravity, constraints) = {
            // AppKit applies the positioner against the monitor's work area,
            // using its native content origin and keeping panels clear of the
            // menu bar and Dock, including when the owner moves. Wayland
            // likewise needs compositor flip/slide: a height-capped submenu
            // anchored low on the screen otherwise still hides its last rows.
            // Wayland requires a nonempty anchor rectangle, including for a
            // caret. A pointer has no extent beyond the protocol's one pixel.
            let size = |rect: crate::graphics::Rect| {
                LogicalSize::new(
                    f64::from(rect.width().max(1.0)),
                    f64::from(rect.height().max(1.0)),
                )
            };
            let flip_both = WindowConstraintAdjustment::FLIP_X | WindowConstraintAdjustment::FLIP_Y;
            let (corner, extent, gravity, flip) = match anchor {
                PopupAnchor::Point(_) => (
                    WindowAnchor::TopLeft,
                    pixel,
                    WindowGravity::BottomRight,
                    flip_both,
                ),
                PopupAnchor::Below(rect) => (
                    WindowAnchor::Bottom,
                    size(rect),
                    WindowGravity::Bottom,
                    WindowConstraintAdjustment::FLIP_Y,
                ),
                PopupAnchor::BelowStart(rect) => (
                    WindowAnchor::BottomLeft,
                    size(rect),
                    WindowGravity::BottomRight,
                    flip_both,
                ),
                PopupAnchor::Beside(rect) => (
                    WindowAnchor::TopRight,
                    size(rect),
                    WindowGravity::BottomRight,
                    flip_both,
                ),
            };
            let anchor_rect = (position, extent);

            (
                corner,
                anchor_rect,
                gravity,
                flip | WindowConstraintAdjustment::SLIDE_X | WindowConstraintAdjustment::SLIDE_Y,
            )
        };

        attributes
            .with_window_type(WindowType::Popup)
            .with_positioner(WindowPositioner::new(
                corner,
                (anchor_rect.0.into(), anchor_rect.1.into()),
                zero.into(),
                gravity,
                constraints,
            ))
    } else {
        // X11 does not implement WindowType::Popup; retain desktop placement.
        attributes.with_position(screen_position())
    };

    popup_role::apply(attributes, role, parent_window_handle)
}

/// Decide from the existing observation; errors/other protocols preserve state.
pub(crate) fn clears_owner_blur_suppression(handle: Result<RawWindowHandle, HandleError>) -> bool {
    // X11 does not support `with_active` or native WindowType::Popup,
    // so mapping a menu can leave keyboard focus on its owner. The
    // first owner blur can therefore be a real application switch,
    // not a focus handoff to the menu. Let Runner defer and resolve it
    // against the hierarchy's native focus, rather than discarding it.
    // Keep the existing suppression on Wayland and Windows unchanged.
    // AppKit explicitly focuses interactive panels after setup and likewise
    // retains its existing owner-to-popup opening handoff suppression.
    handle.is_ok_and(|handle| matches!(handle, RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)))
}
