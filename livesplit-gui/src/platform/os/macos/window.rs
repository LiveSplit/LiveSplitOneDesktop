//! AppKit ordinary-window chrome and native resize policy.
//!
//! Caller-requested borderless windows stay square and edge-to-edge. Winit's
//! AppKit backend tracks their explicit resize gestures without a titled frame;
//! adding that frame here would clip timer layouts to native rounded corners.
//! Editors remain independent windows, not native children of the timer. Native
//! view configuration runs once after attachment, on the owning UI thread.
//! Overlay families use stable nonactivating panels. Fullscreen Space membership
//! is independent of temporary stacking changes while editing or choosing files.
//! Popups and modal lifetimes remain caller-owned.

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

/// Select the stable panel class before creation. Changing NonactivatingPanel
/// after initialization can leave AppKit activation tags inconsistent. Existing
/// macOS attributes are retained; the ordinary production path uses defaults.
pub(crate) fn apply_platform_window_attributes(
    mut attributes: WindowAttributes,
    _owner: Option<crate::platform::os::portable::window::WindowOwner>,
    _show_in_taskbar: bool,
    fullscreen_overlay: bool,
) -> WindowAttributes {
    if fullscreen_overlay {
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

/// Per-window Space policy and the tracked stacking level used for activation.
/// Mode changes alone update AppKit collection behavior; temporary modal lowering
/// only records the level. All state belongs to the native window's UI thread.
#[derive(Default)]
pub(crate) struct Presentation {
    fullscreen_overlay: bool,
    mode: Cell<FullscreenMode>,
    level: Cell<WindowLevel>,
    saved_behavior: Cell<Option<NSWindowCollectionBehavior>>,
}

impl Presentation {
    pub(crate) fn new(fullscreen_overlay: bool, level: WindowLevel) -> Self {
        Self {
            fullscreen_overlay,
            level: Cell::new(level),
            ..Self::default()
        }
    }

    pub(crate) fn participates_in_fullscreen(&self) -> bool {
        self.fullscreen_overlay && self.mode.get() != FullscreenMode::Disabled
    }

    pub(crate) fn set_mode(&self, window: &NativeWindow, mode: FullscreenMode) {
        if self.mode.replace(mode) != mode {
            self.update_spaces(window);
        }
    }

    /// A lowered timer behaves like an ordinary window when clicked. Keep the
    /// panel's nonactivating style fixed: changing it after creation leaves
    /// AppKit's activation tags stale and breaks keyboard focus. Elevated
    /// overlays deliberately leave the game active instead.
    pub(crate) fn activate_on_pointer_press(&self, window: &NativeWindow) {
        if self.fullscreen_overlay && self.level.get() == WindowLevel::Normal {
            let mtm = MainThreadMarker::new()
                .expect("native pointer callbacks run on the AppKit main thread");

            if !NSApplication::sharedApplication(mtm).isActive() {
                window.focus_window();
            }
        }
    }

    /// Track the native level without querying or rewriting Space membership.
    pub(crate) fn set_level(&self, level: WindowLevel) {
        self.level.set(level);
    }

    /// Establish the ordinary baseline before the first show, including when
    /// the initial mode is Disabled and there has been no mode transition.
    pub(crate) fn initialize(&self, window: &NativeWindow, mode: FullscreenMode) {
        self.mode.set(mode);
        self.update_spaces(window);
    }

    fn update_spaces(&self, window: &NativeWindow) {
        if !self.fullscreen_overlay {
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
                // https://github.com/LiveSplit/LiveSplitOneDesktop/issues/3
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

/// Default roles are inferred from the native class. A panel's inferred role
/// can remain auxiliary in the current fullscreen Space even at normal level.
/// Use explicit ordinary-window roles unless the caller already supplied one;
/// FullScreenPrimary explicitly opts out of other apps' fullscreen Spaces.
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
        // The timer must remain visible after focus returns to a game, even
        // while lowered for editing. Its effective level/Space policy controls
        // elevation. Popup panels have their own lifetime and do not attach this
        // ordinary-window observer.
        panel.setHidesOnDeactivate(false);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        WindowLevel,
        platform::os::macos::window::{
            Presentation, activates_on_show, apply_platform_window_attributes, desktop_position,
        },
    };
    use dpi::PhysicalPosition;
    use objc2_app_kit::NSWindowCollectionBehavior as Behavior;
    use std::any::Any;
    use winit::{platform::macos::WindowAttributesMacOS, window::WindowAttributes};

    #[test]
    fn space_membership_survives_lowering_and_disabled_restores_ordinary_roles() {
        let state = Presentation::new(true, WindowLevel::Normal);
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

    #[test]
    fn initial_level_and_fullscreen_participation_are_independent() {
        for mode in [
            crate::FullscreenMode::Disabled,
            crate::FullscreenMode::Overlay,
            crate::FullscreenMode::Auxiliary,
        ] {
            let state = Presentation::new(true, WindowLevel::AlwaysOnTop);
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
        let ordinary = Presentation::new(false, WindowLevel::Normal);
        ordinary.mode.set(crate::FullscreenMode::Overlay);
        assert!(!ordinary.participates_in_fullscreen());
    }

    #[test]
    fn auxiliaries_join_active_space_without_following_all_spaces() {
        let state = Presentation::new(true, WindowLevel::Normal);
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

    #[test]
    fn repeated_modes_preserve_unrelated_native_policy() {
        let state = Presentation::new(true, WindowLevel::Normal);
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
