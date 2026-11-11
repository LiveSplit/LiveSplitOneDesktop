//! winit's active event loop behind the backend contract.
//!
//! [`EventLoop`] is winit's `ActiveEventLoop` viewed through
//! [`EventLoopOps`]. winit lends its event loop only for the duration of a
//! callback, so the runner receives `&EventLoop` borrowed from that same
//! reference; nothing here outlives the callback. Window and popup attributes
//! are built in `definition`; this module only creates the windows.

use crate::{
    GuiResult, WakeHandle, WindowTheme,
    platform::{
        windowing::{EventLoopOps, PopupSpec, WindowSpec},
        winit::{NativeWindow, definition},
    },
};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle};
use std::time::Instant;
use winit::event_loop::{ActiveEventLoop, ControlFlow};

/// winit's active event loop. Only ever handled by reference.
#[repr(transparent)]
pub(crate) struct EventLoop(dyn ActiveEventLoop);

impl EventLoop {
    pub(crate) fn from_winit<'a>(event_loop: &'a (dyn ActiveEventLoop + 'static)) -> &'a Self {
        let pointer = event_loop as *const dyn ActiveEventLoop as *const Self;
        // SAFETY: `EventLoop` is `repr(transparent)` over `dyn ActiveEventLoop`,
        // so both pointers share layout and vtable metadata. The result borrows
        // `event_loop` for the same lifetime and adds no ownership.
        unsafe { &*pointer }
    }
}

impl HasDisplayHandle for EventLoop {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.0.display_handle()
    }
}

impl EventLoopOps for EventLoop {
    fn create_window(&self, spec: &WindowSpec<'_>) -> GuiResult<NativeWindow> {
        let window = self.0.create_window(definition::window_attributes(spec))?;
        Ok(NativeWindow::new(window.into()))
    }

    fn create_popup(&self, spec: &PopupSpec, parent: &NativeWindow) -> GuiResult<NativeWindow> {
        let parent = parent.window_handle()?.as_raw();
        let window = self
            .0
            .create_window(definition::popup_attributes(spec, Some(parent)))?;
        Ok(NativeWindow::new(window.into()))
    }

    fn exit(&self) {
        self.0.exit();
    }

    fn wait_until(&self, deadline: Option<Instant>) {
        self.0
            .set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn system_theme(&self) -> Option<WindowTheme> {
        self.0.system_theme().map(definition::window_theme)
    }

    fn waker(&self) -> WakeHandle {
        let proxy = self.0.create_proxy();
        WakeHandle::from_callback(move || proxy.wake_up())
    }
}
