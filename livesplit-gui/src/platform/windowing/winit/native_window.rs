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
    interaction::events::CursorIcon,
    platform::windowing::{
        ImeRequest, ImeRequestError, MonitorBounds, NativeWindowOps,
        winit::{definition, input, window::window_id},
    },
};
use dpi::{LogicalPosition, PhysicalPosition, PhysicalSize, Size};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
use std::rc::{Rc, Weak};
use winit::{cursor::Cursor, window as native};

#[derive(Clone, Debug)]
pub(crate) struct NativeWindow(Rc<dyn native::Window>);

/// A reference that does not keep the window open, for services that must
/// observe a window without extending its lifetime: content's
/// `NativeModalHost` and the macOS scroll and switch hosts.
#[derive(Clone)]
pub(crate) struct WeakNativeWindow(Weak<dyn native::Window>);

impl NativeWindow {
    pub(crate) fn new(window: Rc<dyn native::Window>) -> Self {
        Self(window)
    }

    /// winit's window, for the macOS platform services (AppKit extras such as
    /// non-activating panels) and desktop tests only (see the module docs).
    /// Other builds leave it out, so their services cannot come to depend on
    /// winit.
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn winit(&self) -> &Rc<dyn native::Window> {
        &self.0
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
        self.0.window_handle()
    }
}

impl NativeWindowOps for NativeWindow {
    fn id(&self) -> WindowId {
        window_id(self.0.id())
    }

    fn scale_factor(&self) -> f64 {
        self.0.scale_factor()
    }

    fn surface_size(&self) -> PhysicalSize<u32> {
        self.0.surface_size()
    }

    fn request_surface_size(&self, size: Size) -> Option<PhysicalSize<u32>> {
        self.0.request_surface_size(size)
    }

    fn surface_position(&self) -> PhysicalPosition<i32> {
        self.0.surface_position()
    }

    fn outer_position(&self) -> Option<PhysicalPosition<i32>> {
        self.0.outer_position().ok()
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
            .outer_position()
            .ok()
            .map(|position| position.to_logical(self.scale_factor()))
    }

    fn set_outer_position(&self, position: PhysicalPosition<i32>) {
        self.0.set_outer_position(position.into());
    }

    fn outer_size(&self) -> PhysicalSize<u32> {
        self.0.outer_size()
    }

    fn monitor_bounds(&self) -> MonitorBounds {
        let Some(monitor) = self.0.current_monitor() else {
            return MonitorBounds::NoMonitor;
        };

        match (monitor.position(), monitor.current_video_mode()) {
            (Some(position), Some(mode)) => MonitorBounds::Known(position, mode.size()),
            _ => MonitorBounds::Unknown,
        }
    }

    fn title(&self) -> String {
        self.0.title()
    }

    fn popup_area(&self) -> MonitorBounds {
        crate::platform::window::window_popup_area(self)
    }

    fn set_title(&self, title: &str) {
        self.0.set_title(title);
    }

    fn set_theme(&self, theme: Option<WindowTheme>) {
        self.0.set_theme(theme.map(definition::native_theme));
    }

    fn set_window_level(&self, level: WindowLevel) {
        self.0.set_window_level(definition::window_level(level));
    }

    fn set_visible(&self, visible: bool) {
        self.0.set_visible(visible);
    }

    fn is_minimized(&self) -> Option<bool> {
        self.0.is_minimized()
    }

    fn has_focus(&self) -> bool {
        self.0.has_focus()
    }

    #[cfg(target_os = "linux")]
    fn uses_popup_grab(&self) -> bool {
        use winit::platform::wayland::WindowExtWayland;
        self.0.uses_popup_grab()
    }

    fn focus_window(&self) {
        self.0.focus_window();
    }

    fn set_cursor(&self, cursor: CursorIcon) {
        self.0.set_cursor(Cursor::Icon(cursor));
    }

    fn request_redraw(&self) {
        self.0.request_redraw();
    }

    fn pre_present_notify(&self) {
        self.0.pre_present_notify();
    }

    fn drag_window(&self) -> GuiResult<()> {
        Ok(self.0.drag_window()?)
    }

    fn request_ime_update(&self, request: ImeRequest) -> Result<(), ImeRequestError> {
        self.0
            .request_ime_update(input::ime_request(request))
            .map_err(input::ime_request_error)
    }

    fn drag_resize_window(&self, direction: ResizeDirection) -> GuiResult<()> {
        Ok(self
            .0
            .drag_resize_window(definition::resize_direction(direction))?)
    }
}
