//! macOS window attributes, fullscreen Space membership and click activation.
//!
//! Winit owns the native windows; callers use this policy on their UI thread.
//! Borderless windows retain square frames, and view configuration runs after
//! attachment. Popup and modal lifetimes remain caller-owned.

use crate::{
    FullscreenMode, GuiResult, WindowLevel, diagnostics,
    platform::{
        backend::NativeWindow,
        windowing::{MonitorBounds, NativeWindowOps},
    },
};
use dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSPanel, NSScreen, NSView, NSWindowCollectionBehavior, NSWindowTabbingMode,
};
use objc2_foundation::NSPoint;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{any::Any, cell::Cell, io};
use winit::{platform::macos::WindowAttributesMacOS, window::WindowAttributes};

pub(crate) use crate::platform::os::portable::window::{
    native_owner_window, presenter_uses_transparency, sync_modal_window_states,
};

/// Configures macOS-specific window attributes.
/// Note: Select the stable panel class before creation. Changing NonactivatingPanel
/// after initialization can leave AppKit activation tags inconsistent. Existing
/// macOS attributes are retained; the ordinary production path uses defaults.
pub(crate) fn apply_platform_window_attributes(
    mut attributes: WindowAttributes,
    _owner: Option<crate::platform::os::portable::window::WindowOwner>,
    _show_in_taskbar: bool,
    supports_fullscreen_modes: bool,
) -> WindowAttributes {
    if supports_fullscreen_modes {
        let native = attributes
            .platform
            .as_deref()
            .and_then(|platform| (platform as &dyn Any).downcast_ref::<WindowAttributesMacOS>())
            .cloned()
            .unwrap_or_default()
            .with_panel(true);
        attributes = attributes.with_platform_attributes(Box::new(native));
    }
    attributes
}

/// Manages a window's fullscreen Space membership and activation behavior.
/// The tracked window level guides activation; Winit applies the native level.
/// Mode changes update collection behavior independently of temporary lowering.
/// All state belongs to the native window's UI thread.
#[derive(Default)]
pub(crate) struct OverlayBehavior {
    supports_fullscreen_modes: bool,
    mode: Cell<FullscreenMode>,
    level: Cell<WindowLevel>,
    saved_behavior: Cell<Option<NSWindowCollectionBehavior>>,
}

impl OverlayBehavior {
    pub(crate) fn new(supports_fullscreen_modes: bool, level: WindowLevel) -> Self {
        Self {
            supports_fullscreen_modes,
            level: Cell::new(level),
            ..Self::default()
        }
    }

    pub(crate) fn participates_in_fullscreen(&self) -> bool {
        self.supports_fullscreen_modes && self.mode.get() != FullscreenMode::Disabled
    }

    /// Updates the window's fullscreen mode when it changes.
    pub(crate) fn set_mode(&self, window: &NativeWindow, mode: FullscreenMode) {
        if self.mode.replace(mode) != mode {
            self.update_spaces(window);
        }
    }

    /// Gives clicked windows keyboard focus when they are at the normal level.
    /// Note: Keep the nonactivating panel style fixed after creation to avoid
    /// stale AppKit activation tags and broken focus. Elevated overlays leave
    /// the game active.
    pub(crate) fn activate_on_pointer_press(&self, window: &NativeWindow) {
        if self.supports_fullscreen_modes && self.level.get() == WindowLevel::Normal {
            let mtm = MainThreadMarker::new()
                .expect("native pointer callbacks run on the AppKit main thread");

            if !NSApplication::sharedApplication(mtm).isActive() {
                window.focus_window();
            }
        }
    }

    /// Updates the tracked window level.
    pub(crate) fn set_level(&self, level: WindowLevel) {
        self.level.set(level);
    }

    /// Initializes the window's fullscreen mode.
    /// Note: Initial Disabled mode also needs ordinary collection roles before
    /// the first show, even though no mode transition has occurred.
    pub(crate) fn initialize(&self, window: &NativeWindow, mode: FullscreenMode) {
        self.mode.set(mode);
        self.update_spaces(window);
    }

    fn update_spaces(&self, window: &NativeWindow) {
        if !self.supports_fullscreen_modes {
            return;
        }

        let Some(native) = native_view(window).and_then(NSView::window) else {
            diagnostics::report(format_args!(
                "Cannot update window Space membership without an attached AppKit view"
            ));
            return;
        };

        let current = native.collectionBehavior();
        let behavior = self.collection_behavior(current);

        if behavior != current {
            native.setCollectionBehavior(behavior);
        }
    }

    fn collection_behavior(
        &self,
        current: NSWindowCollectionBehavior,
    ) -> NSWindowCollectionBehavior {
        use NSWindowCollectionBehavior as Behavior;

        // These groups contain mutually exclusive alternatives. Save only the
        // bits we replace so changes to unrelated Mission Control/cycling policy
        // survive lowering, and repeated promotions never save our own override.
        let controlled = Behavior::CanJoinAllSpaces
            | Behavior::MoveToActiveSpace
            | Behavior::FullScreenPrimary
            | Behavior::FullScreenAuxiliary
            | Behavior::FullScreenNone
            | Behavior::Primary
            | Behavior::Auxiliary
            | Behavior::CanJoinAllApplications;

        match self.mode.get() {
            FullscreenMode::Overlay | FullscreenMode::Auxiliary => {
                if self.saved_behavior.get().is_none() {
                    self.saved_behavior
                        .set(Some(normal_collection_behavior(current) & controlled));
                }

                // On macOS 13+ (our minimum), CanJoinAllApplications explicitly
                // permits a floating window to join OTHER apps' fullscreen
                // Spaces. FullScreenAuxiliary alone describes an auxiliary to
                // this app's fullscreen window. This also requires a native
                // nonactivating panel; an ordinary NSWindow is not eligible.
                // https://developer.apple.com/documentation/appkit/nswindow/collectionbehavior-swift.struct/canjoinallapplications
                (current & !controlled)
                    | if self.mode.get() == FullscreenMode::Overlay {
                        Behavior::CanJoinAllSpaces
                    } else {
                        Behavior::MoveToActiveSpace
                    }
                    | Behavior::FullScreenAuxiliary
                    | Behavior::CanJoinAllApplications
            }
            FullscreenMode::Disabled => self.saved_behavior.take().map_or_else(
                || normal_collection_behavior(current),
                |saved| (current & !controlled) | saved,
            ),
        }
    }
}

/// Applies ordinary window roles when none are specified.
/// Note: AppKit infers default roles from the native class. A panel can remain
/// auxiliary in the current fullscreen Space even at normal level; explicit
/// FullScreenPrimary opts out of other apps' fullscreen Spaces.
fn normal_collection_behavior(
    mut behavior: NSWindowCollectionBehavior,
) -> NSWindowCollectionBehavior {
    use NSWindowCollectionBehavior as Behavior;

    if !behavior
        .intersects(Behavior::Primary | Behavior::Auxiliary | Behavior::CanJoinAllApplications)
    {
        behavior |= Behavior::Primary;
    }

    if !behavior.intersects(
        Behavior::FullScreenPrimary | Behavior::FullScreenAuxiliary | Behavior::FullScreenNone,
    ) {
        behavior |= Behavior::FullScreenPrimary;
    }

    behavior
}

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

    if let Some(panel) = window.downcast_ref::<NSPanel>() {
        // Keep panels visible when the application loses focus.
        panel.setHidesOnDeactivate(false);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        WindowLevel,
        platform::os::macos::window::{
            OverlayBehavior, activates_on_show, apply_platform_window_attributes, desktop_position,
        },
    };
    use dpi::PhysicalPosition;
    use objc2_app_kit::NSWindowCollectionBehavior as Behavior;
    use std::any::Any;
    use winit::{platform::macos::WindowAttributesMacOS, window::WindowAttributes};

    // Check that lowering keeps Space membership and disabling restores ordinary roles.
    #[test]
    fn space_membership_survives_lowering_and_disabled_restores_ordinary_roles() {
        let state = OverlayBehavior::new(true, WindowLevel::Normal);
        state.mode.set(crate::FullscreenMode::Overlay);
        let elevated = state.collection_behavior(Behavior::Default);
        assert!(elevated.contains(Behavior::CanJoinAllSpaces | Behavior::CanJoinAllApplications));
        state.set_level(WindowLevel::Normal);
        assert_eq!(state.collection_behavior(elevated), elevated);
        state.mode.set(crate::FullscreenMode::Disabled);
        assert_eq!(
            state.collection_behavior(elevated),
            Behavior::Primary | Behavior::FullScreenPrimary
        );
    }

    // Check that changing the tracked level leaves fullscreen participation unchanged.
    #[test]
    fn initial_level_and_fullscreen_participation_are_independent() {
        for mode in [
            crate::FullscreenMode::Disabled,
            crate::FullscreenMode::Overlay,
            crate::FullscreenMode::Auxiliary,
        ] {
            let state = OverlayBehavior::new(true, WindowLevel::AlwaysOnTop);
            assert_eq!(state.level.get(), WindowLevel::AlwaysOnTop);
            state.mode.set(mode);
            assert_eq!(
                state.participates_in_fullscreen(),
                mode != crate::FullscreenMode::Disabled
            );
            let behavior = state.collection_behavior(Behavior::Default);
            let saved = state.saved_behavior.get();
            state.set_level(WindowLevel::Normal);
            assert_eq!(state.mode.get(), mode);
            assert_eq!(state.saved_behavior.get(), saved);
            assert_eq!(state.collection_behavior(behavior), behavior);
        }
        let ordinary = OverlayBehavior::new(false, WindowLevel::Normal);
        ordinary.mode.set(crate::FullscreenMode::Overlay);
        assert!(!ordinary.participates_in_fullscreen());
    }

    // Check that auxiliary windows join the current Space without following all Spaces.
    #[test]
    fn auxiliaries_join_active_space_without_following_all_spaces() {
        let state = OverlayBehavior::new(true, WindowLevel::Normal);
        state.mode.set(crate::FullscreenMode::Auxiliary);
        let auxiliary = state.collection_behavior(Behavior::Primary | Behavior::FullScreenPrimary);
        assert!(auxiliary.contains(
            Behavior::MoveToActiveSpace
                | Behavior::FullScreenAuxiliary
                | Behavior::CanJoinAllApplications
        ));
        assert!(!auxiliary.intersects(
            Behavior::CanJoinAllSpaces | Behavior::Primary | Behavior::FullScreenPrimary
        ));
        state.mode.set(crate::FullscreenMode::Disabled);
        assert_eq!(
            state.collection_behavior(auxiliary),
            Behavior::Primary | Behavior::FullScreenPrimary
        );
    }

    // Check that mode changes preserve unrelated native window flags.
    #[test]
    fn repeated_modes_preserve_unrelated_native_policy() {
        let state = OverlayBehavior::new(true, WindowLevel::Normal);
        state.mode.set(crate::FullscreenMode::Overlay);
        let elevated = state.collection_behavior(Behavior::Managed);
        assert_eq!(state.collection_behavior(elevated), elevated);
        state.mode.set(crate::FullscreenMode::Auxiliary);
        let auxiliary =
            state.collection_behavior((elevated & !Behavior::Managed) | Behavior::IgnoresCycle);
        state.mode.set(crate::FullscreenMode::Disabled);
        assert_eq!(
            state.collection_behavior(auxiliary),
            Behavior::Primary | Behavior::FullScreenPrimary | Behavior::IgnoresCycle
        );
    }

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
        let actual = apply_platform_window_attributes(attributes, None, true, false);
        assert!(!actual.decorations);
        assert!(actual.resizable);
        assert!(actual.transparent);
        assert!(actual.platform.is_none());

        let editor =
            apply_platform_window_attributes(WindowAttributes::default(), None, true, false);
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
            false,
        );

        let native = (actual.platform.as_deref().unwrap() as &dyn Any)
            .downcast_ref::<WindowAttributesMacOS>()
            .unwrap();
        assert_eq!(native, &requested);
    }
}
