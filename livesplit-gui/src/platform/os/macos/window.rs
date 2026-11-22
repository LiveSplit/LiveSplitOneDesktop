//! AppKit ordinary-window chrome and native resize policy.
//!
//! Caller-requested borderless windows stay square and edge-to-edge. Winit's
//! AppKit backend tracks their explicit resize gestures without a titled frame;
//! adding that frame here would clip timer layouts to native rounded corners.
//! Editors remain independent windows, not native children of the timer. Native
//! view configuration runs once after attachment, on the owning UI thread.

use crate::{
    GuiResult,
    platform::{
        backend::NativeWindow,
        windowing::{MonitorBounds, NativeWindowOps},
    },
};
use dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSView, NSWindowTabbingMode};
use objc2_foundation::NSPoint;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::io;

pub(crate) use crate::platform::os::portable::window::{
    apply_platform_window_attributes, native_owner_window, presenter_uses_transparency,
    sync_modal_window_states,
};

/// Translate the view itself through AppKit's screen coordinates. Winit reports
/// anchored popup positions relative to their parent; adding surface_position
/// to that value cannot produce a desktop coordinate for submenu pointer aim.
pub(crate) fn window_known_surface_screen_position(
    window: &NativeWindow,
) -> Option<PhysicalPosition<i32>> {
    let view = native_view(window)?;
    let native = view.window()?;
    let bounds = view.bounds();
    let top = if view.isFlipped() {
        bounds.origin.y
    } else {
        bounds.max().y
    };
    let point = native
        .convertPointToScreen(view.convertPoint_toView(NSPoint::new(bounds.origin.x, top), None));
    screen_position(point.x, point.y, window.scale_factor())
}

pub(crate) fn window_surface_screen_position(window: &NativeWindow) -> PhysicalPosition<i32> {
    window_known_surface_screen_position(window).unwrap_or_else(|| window.surface_position())
}

/// Size menus against the same visible frame AppKit uses when fitting panels,
/// excluding the menu bar and side/bottom Dock rather than the entire screen.
pub(crate) fn window_popup_area(window: &NativeWindow) -> MonitorBounds {
    let area = || {
        let native = native_view(window)?.window()?;
        let screen = native.screen()?;
        let frame = screen.visibleFrame();
        let scale = screen.backingScaleFactor();
        let origin = screen_position(frame.origin.x, frame.max().y, scale)?;
        let size = LogicalSize::new(frame.size.width, frame.size.height).to_physical(scale);
        Some(MonitorBounds::Known(origin, size))
    };
    area().unwrap_or(MonitorBounds::Unknown)
}

fn native_view(window: &NativeWindow) -> Option<&NSView> {
    let RawWindowHandle::AppKit(raw) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: The borrowed native window owns this view, and all callers run
    // on its UI thread. No view reference escapes the window's borrow.
    Some(unsafe { raw.ns_view.cast::<NSView>().as_ref() })
}

fn screen_position(x: f64, y: f64, scale: f64) -> Option<PhysicalPosition<i32>> {
    let mtm = MainThreadMarker::new()?;
    // AppKit's desktop origin is the first screen's upper left, not the main
    // (key-window) screen. This matches winit's monitor-coordinate convention.
    let screens = NSScreen::screens(mtm);
    let primary = screens.firstObject()?;
    Some(desktop_position(x, y, primary.frame().max().y, scale))
}

/// AppKit uses a bottom-left origin in points; the backend contract uses the
/// primary screen's top-left origin in physical pixels for every window.
fn desktop_position(x: f64, y: f64, primary_top: f64, scale: f64) -> PhysicalPosition<i32> {
    LogicalPosition::new(x, primary_top - y).to_physical(scale)
}

/// Creation is hidden until presentation resources are ready. AppKit visibility
/// deliberately does not activate a window, so honor the caller's activation
/// request at that later boundary. Modal windows must receive input as well.
pub(crate) fn activates_on_show(active: bool, modal: bool) -> bool {
    active || modal
}

/// Prevent unrelated editors from being merged into AppKit tabs. This is a
/// per-window setting, not a process-wide preference. Winit has no attribute for
/// `Disallowed`; its optional tabbing identifier instead requests `Preferred`.
pub(crate) fn configure_view(view: &NSView) -> GuiResult<()> {
    let window = view
        .window()
        .ok_or_else(|| io::Error::other("AppKit window configuration requires an attached view"))?;
    window.setTabbingMode(NSWindowTabbingMode::Disallowed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::platform::os::macos::window::{
        activates_on_show, apply_platform_window_attributes, desktop_position,
    };
    use dpi::PhysicalPosition;
    use std::any::Any;
    use winit::{platform::macos::WindowAttributesMacOS, window::WindowAttributes};

    #[test]
    fn deferred_show_honors_activation_without_focusing_passive_windows() {
        let ordinary = WindowAttributes::default();
        let passive = WindowAttributes::default().with_active(false);
        assert!(activates_on_show(ordinary.active, false));
        assert!(!activates_on_show(passive.active, false));
        assert!(activates_on_show(passive.active, true));
    }

    #[test]
    fn screen_conversion_keeps_offset_roots_and_flipped_children_in_one_space() {
        let root = desktop_position(300.0, 880.0, 1080.0, 1.0);
        let right = desktop_position(492.0, 880.0, 1080.0, 1.0);
        let flipped = desktop_position(108.0, 1051.0, 1080.0, 1.0);
        assert_eq!(root, PhysicalPosition::new(300, 200));
        assert_eq!((right.x - root.x, right.y - root.y), (192, 0));
        assert_eq!((flipped.x - root.x, flipped.y - root.y), (-192, -171));
        assert_eq!(
            desktop_position(300.0, 880.0, 1080.0, 2.0),
            PhysicalPosition::new(600, 400)
        );
    }

    #[test]
    fn borderless_timer_keeps_square_frame_resizing_and_transparency() {
        let attributes = WindowAttributes::default()
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(true);
        let actual = apply_platform_window_attributes(attributes, None, true);
        assert!(!actual.decorations);
        assert!(actual.resizable);
        assert!(actual.transparent);
        assert!(actual.platform.is_none());

        let editor = apply_platform_window_attributes(WindowAttributes::default(), None, true);
        assert!(editor.decorations);
        assert!(editor.platform.is_none());
    }

    #[test]
    fn borderless_policy_preserves_caller_native_options() {
        let requested = WindowAttributesMacOS::default().with_has_shadow(false);

        let actual = apply_platform_window_attributes(
            WindowAttributes::default()
                .with_decorations(false)
                .with_platform_attributes(Box::new(requested.clone())),
            None,
            true,
        );

        let native = (actual.platform.as_deref().unwrap() as &dyn Any)
            .downcast_ref::<WindowAttributesMacOS>()
            .unwrap();
        assert_eq!(native, &requested);
    }
}
