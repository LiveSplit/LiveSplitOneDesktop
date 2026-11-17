//! AppKit ordinary-window chrome and native resize policy.
//!
//! Caller-requested borderless windows stay square and edge-to-edge. Winit's
//! AppKit backend tracks their explicit resize gestures without a titled frame;
//! adding that frame here would clip timer layouts to native rounded corners.
//! Editors remain independent windows, not native children of the timer. Native
//! view configuration runs once after attachment, on the owning UI thread.

use crate::GuiResult;
use objc2_app_kit::{NSView, NSWindowTabbingMode};
use std::io;

pub(crate) use crate::platform::portable::window::{
    apply_platform_window_attributes, native_owner_window, presenter_uses_transparency,
    sync_modal_window_states, window_known_surface_screen_position, window_surface_screen_position,
};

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
    use crate::platform::macos::window::{activates_on_show, apply_platform_window_attributes};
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
