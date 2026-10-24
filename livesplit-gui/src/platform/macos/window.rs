//! AppKit ordinary-window chrome and native resize policy.
//!
//! Caller-requested borderless windows retain their edge-to-edge content but use
//! a titled NSWindow internally, because AppKit only provides native edge resize
//! for that style and winit cannot start a programmatic resize drag on macOS.
//! Editors remain independent windows, not native children of the timer. Native
//! view configuration runs once after attachment, on the owning UI thread.

use crate::GuiResult;
use objc2_app_kit::{NSView, NSWindowTabbingMode};
use std::{any::Any, io};
use winit::{
    platform::macos::WindowAttributesMacOS,
    window::{WindowAttributes, WindowType},
};

pub(crate) use crate::platform::portable::window::{
    WindowOwner, native_owner_window, presenter_uses_transparency, sync_modal_window_states,
    window_surface_screen_position,
};

/// Creation is hidden until presentation resources are ready. AppKit visibility
/// deliberately does not activate a window, so honor the caller's activation
/// request at that later boundary. Modal windows must receive input as well.
pub(crate) fn activates_on_show(active: bool, modal: bool) -> bool {
    active || modal
}

/// Preserve normal editor chrome. A caller's borderless ordinary window gets
/// hidden native chrome without setting `titlebar_hidden`: that flag would
/// select a truly borderless NSWindow and lose native edge resizing again.
pub(crate) fn apply_platform_window_attributes(
    attributes: WindowAttributes,
    _owner: Option<WindowOwner>,
    _show_in_taskbar: bool,
) -> WindowAttributes {
    if attributes.decorations || attributes.window_type() != WindowType::Window {
        return attributes;
    }

    let native = attributes
        .platform
        .as_deref()
        .and_then(|native| (native as &dyn Any).downcast_ref::<WindowAttributesMacOS>())
        .cloned()
        .unwrap_or_default();

    attributes
        .with_decorations(true)
        .with_platform_attributes(Box::new(
            native
                .with_titlebar_hidden(false)
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_titlebar_buttons_hidden(true)
                .with_fullsize_content_view(true),
        ))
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
    fn edge_to_edge_windows_keep_resizing_and_transparency_with_native_chrome_hidden() {
        let attributes = WindowAttributes::default()
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(true);
        let actual = apply_platform_window_attributes(attributes, None, true);
        assert!(actual.decorations);
        assert!(actual.resizable);
        assert!(actual.transparent);
        let native = (actual.platform.as_deref().unwrap() as &dyn Any)
            .downcast_ref::<WindowAttributesMacOS>()
            .unwrap();
        assert_eq!(
            native,
            &WindowAttributesMacOS::default()
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_titlebar_buttons_hidden(true)
                .with_fullsize_content_view(true),
        );

        let editor = apply_platform_window_attributes(WindowAttributes::default(), None, true);
        assert!(editor.decorations);
        assert!(editor.platform.is_none());
    }

    #[test]
    fn hidden_chrome_preserves_other_caller_native_options() {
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
        assert_eq!(
            native,
            &requested
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_titlebar_buttons_hidden(true)
                .with_fullsize_content_view(true),
        );
    }
}
