//! The winit backend's native window: winit's window behind the backend
//! contract.
//!
//! [`NativeWindow`] owns one strong reference to winit's window. The runner's
//! window state holds the reference that keeps the window open; presenters and
//! platform services hold clones only while they serve that window. Code that
//! must stay backend-neutral (the runner, Windows platform services) uses the
//! [`NativeWindowOps`] contract and the raw handle. Only the winit backend
//! itself and the macOS platform services, whose backend is always winit, may
//! reach winit's window through `NativeWindow::winit`.

use crate::{
    GuiResult, WindowId, WindowLevel, WindowTheme,
    host::window::ResizeDirection,
    interaction::events::{CursorIcon, ImeHint},
    platform::windowing::{
        ImeRequest, ImeRequestError, MonitorBounds, NativeWindowOps,
        winit::{definition, input, text_drag::Request, window::window_id},
    },
};
use dpi::{LogicalPosition, PhysicalPosition, PhysicalSize, Size};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
use std::{
    cell::Cell,
    fmt,
    rc::{Rc, Weak},
};
use winit::{cursor::Cursor, window as native};

#[cfg(target_os = "macos")]
use crate::platform::os::macos::window::OverlayBehavior;

#[derive(Clone)]
pub(crate) struct NativeWindow(Rc<WindowState>);

struct WindowState {
    window: Rc<dyn native::Window>,
    #[cfg(target_os = "macos")]
    overlay_behavior: OverlayBehavior,
    // A widget queues during pointer dispatch. The adapter consumes the request
    // as soon as that callback unwinds, while the native press is still valid.
    drag: Cell<Option<Request>>,
}

impl fmt::Debug for NativeWindow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.window.fmt(f)
    }
}

/// A reference that does not keep the window open, for services that must
/// observe a window without extending its lifetime: content's
/// `NativeModalHost` and the macOS scroll and switch hosts.
#[derive(Clone)]
pub(crate) struct WeakNativeWindow(Weak<WindowState>);

impl NativeWindow {
    pub(crate) fn new(
        window: Rc<dyn native::Window>,
        _supports_fullscreen_modes: bool,
        _level: WindowLevel,
    ) -> Self {
        Self(Rc::new(WindowState {
            window,
            #[cfg(target_os = "macos")]
            overlay_behavior: OverlayBehavior::new(_supports_fullscreen_modes, _level),
            drag: Cell::default(),
        }))
    }

    /// winit's window, for the macOS platform services (AppKit extras such as
    /// non-activating panels) and desktop tests only (see the module docs).
    /// Other builds leave it out, so their services cannot come to depend on
    /// winit.
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn winit(&self) -> &Rc<dyn native::Window> {
        &self.0.window
    }

    pub(crate) fn take_drag(&self) -> Option<Request> {
        self.0.drag.take()
    }

    pub(crate) fn queue_drag(&self, request: Request) {
        self.0.drag.set(Some(request));
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn participates_in_fullscreen(&self) -> bool {
        self.0.overlay_behavior.participates_in_fullscreen()
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn initialize_fullscreen(&self, mode: crate::FullscreenMode) {
        self.0.overlay_behavior.initialize(self, mode);
    }

    pub(crate) fn downgrade(&self) -> WeakNativeWindow {
        WeakNativeWindow(Rc::downgrade(&self.0))
    }
}

impl WeakNativeWindow {
    pub(crate) fn upgrade(&self) -> Option<NativeWindow> {
        self.0.upgrade().map(NativeWindow)
    }
}

impl HasWindowHandle for NativeWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window.window_handle()
    }
}

impl NativeWindowOps for NativeWindow {
    fn id(&self) -> WindowId {
        window_id(self.0.window.id())
    }

    fn scale_factor(&self) -> f64 {
        self.0.window.scale_factor()
    }

    fn surface_size(&self) -> PhysicalSize<u32> {
        self.0.window.surface_size()
    }

    fn request_surface_size(&self, size: Size) -> Option<PhysicalSize<u32>> {
        self.0.window.request_surface_size(size)
    }

    fn surface_position(&self) -> PhysicalPosition<i32> {
        self.0.window.surface_position()
    }

    fn outer_position(&self) -> Option<PhysicalPosition<i32>> {
        self.0.window.outer_position().ok()
    }

    fn popup_parent_position(&self) -> Option<LogicalPosition<f64>> {
        // Wayland's popup implementation exposes xdg_popup.configure's
        // parent-relative coordinates through outer_position. Toplevels on
        // that protocol return no position. Never treat this as screen space.
        if !matches!(
            self.window_handle().ok()?.as_raw(),
            RawWindowHandle::Wayland(_)
        ) {
            return None;
        }
        self.0
            .window
            .outer_position()
            .ok()
            .map(|position| position.to_logical(self.scale_factor()))
    }

    fn set_outer_position(&self, position: PhysicalPosition<i32>) {
        self.0.window.set_outer_position(position.into());
    }

    fn outer_size(&self) -> PhysicalSize<u32> {
        self.0.window.outer_size()
    }

    fn monitor_bounds(&self) -> MonitorBounds {
        let Some(monitor) = self.0.window.current_monitor() else {
            return MonitorBounds::NoMonitor;
        };

        match (monitor.position(), monitor.current_video_mode()) {
            (Some(position), Some(mode)) => MonitorBounds::Known(position, mode.size()),
            _ => MonitorBounds::Unknown,
        }
    }

    fn title(&self) -> String {
        self.0.window.title()
    }

    fn popup_area(&self) -> MonitorBounds {
        crate::platform::window::window_popup_area(self)
    }

    fn set_title(&self, title: &str) {
        self.0.window.set_title(title);
    }

    fn set_theme(&self, theme: Option<WindowTheme>) {
        self.0.window.set_theme(theme.map(definition::native_theme));
    }

    fn set_fullscreen_mode(&self, _mode: crate::FullscreenMode) {
        #[cfg(target_os = "macos")]
        self.0.overlay_behavior.set_mode(self, _mode);
    }

    fn activate_on_pointer_press(&self) {
        #[cfg(target_os = "macos")]
        self.0.overlay_behavior.activate_on_pointer_press(self);
    }

    fn set_window_level(&self, level: WindowLevel) {
        #[cfg(target_os = "macos")]
        self.0.overlay_behavior.set_level(level);

        self.0
            .window
            .set_window_level(definition::window_level(level));
    }

    fn set_visible(&self, visible: bool) {
        self.0.window.set_visible(visible);
    }

    fn is_minimized(&self) -> Option<bool> {
        self.0.window.is_minimized()
    }

    fn has_focus(&self) -> bool {
        self.0.window.has_focus()
    }

    #[cfg(target_os = "linux")]
    fn uses_popup_grab(&self) -> bool {
        use winit::platform::wayland::WindowExtWayland;
        self.0.window.uses_popup_grab()
    }

    fn focus_window(&self) {
        self.0.window.focus_window();
    }

    fn set_cursor(&self, cursor: CursorIcon) {
        self.0.window.set_cursor(Cursor::Icon(cursor));
    }

    fn request_redraw(&self) {
        self.0.window.request_redraw();
    }

    fn pre_present_notify(&self) {
        self.0.window.pre_present_notify();
    }

    fn text_drag_source(&self) -> Option<&dyn crate::TextDragSource> {
        Some(self)
    }

    fn drag_window(&self) -> GuiResult<()> {
        Ok(self.0.window.drag_window()?)
    }

    const IME_HINTS: ImeHint = ImeHint::SENSITIVE_DATA;

    fn request_ime_update(&self, request: ImeRequest) -> Result<(), ImeRequestError> {
        self.0
            .window
            .request_ime_update(input::ime_request(request))
            .map_err(input::ime_request_error)
    }

    fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()> {
        Ok(self
            .0
            .window
            .drag_resize_window(definition::resize_direction(direction))?)
    }
}
