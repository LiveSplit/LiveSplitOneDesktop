//! winit's active event loop behind the backend contract.
//!
//! [`run`] builds winit's event loop and drives an [`EventHandler`] with it.
//! [`EventLoop`] is winit's `ActiveEventLoop` viewed through
//! [`EventLoopOps`]. winit lends its event loop only for the duration of a
//! callback, so the runner receives `&EventLoop` borrowed from that same
//! reference; nothing here outlives the callback. Window and popup attributes
//! are built in `definition`; this module only creates the windows.

use crate::{
    GuiResult, WakeHandle, WindowTheme,
    platform::{
        desktop::application::Session as NativeApplication,
        windowing::{
            EventHandler, EventLoopOps, PopupSpec, WindowSpec,
            winit::{NativeWindow, definition, handler::Adapter, x11_popup_input::PopupPointer},
        },
    },
};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};
use std::time::Instant;
use winit::{
    error::CreateWindowError,
    event_loop::{
        ActiveEventLoop, ControlFlow, EventLoop as WinitEventLoop, EventLoopBuilder,
        EventLoopProxy, OwnedDisplayHandle,
    },
};

#[cfg(target_os = "macos")]
use crate::platform::windowing::NativeWindowOps;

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
        let window = NativeWindow::new(window.into(), spec.definition.fullscreen_overlay);
        // Apply AppKit's effective-level policy before the ordinary window
        // is first shown, just as on later updates and native modal lowering.
        // Popups retain their separate creation/parenting policy below.
        #[cfg(target_os = "macos")]
        {
            window.set_fullscreen_mode(spec.definition.fullscreen_mode);
            window.set_window_level(spec.definition.window_level);
        }
        Ok(window)
    }

    fn create_popup(
        &self,
        spec: &PopupSpec,
        parent: &NativeWindow,
    ) -> GuiResult<Option<NativeWindow>> {
        let attributes = definition::popup_attributes(spec, parent)?;
        match self.0.create_window(attributes) {
            Ok(window) => Ok(Some(NativeWindow::new(window.into(), false))),
            // A popup dismissed before configuration never had a native window
            // to publish. Connection and protocol errors still reach the runner.
            Err(CreateWindowError::PopupDismissed) => Ok(None),
            Err(error) => Err(error.into()),
        }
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
        wake_handle(self.0.create_proxy())
    }
}

/// The display connection presentation is created with. It stays valid after
/// the event loop exits, so presenters may outlive individual callbacks.
pub(crate) type OwnedDisplay = OwnedDisplayHandle;

/// What the backend provides before its event loop starts.
pub(crate) struct Startup {
    /// Wakes this event loop from any thread.
    pub(crate) wake: WakeHandle,
    /// The display connection to create presentation with.
    pub(crate) display: OwnedDisplay,
}

/// Build the event loop, let `start` set up the handler with what the backend
/// provides, and run until the handler exits. `custom_menu` tells macOS that
/// the application publishes its own menu bar instead of winit's English
/// default. Errors from building the loop, from `start` or from running it are
/// returned; the handler is dropped before this returns.
pub(crate) fn run<H: EventHandler + 'static>(
    custom_menu: bool,
    start: impl FnOnce(Startup) -> GuiResult<H>,
) -> GuiResult<()> {
    let mut builder = WinitEventLoop::builder();
    NativeApplication::configure_event_loop(&mut builder, custom_menu);
    run_with(builder, start)
}

fn run_with<H: EventHandler + 'static>(
    mut builder: EventLoopBuilder,
    start: impl FnOnce(Startup) -> GuiResult<H>,
) -> GuiResult<()> {
    let event_loop = builder.build()?;
    event_loop.set_control_flow(ControlFlow::Wait);

    // `start` runs after winit created the native application (NSApplication
    // on macOS) and before its event loop starts, so startup deliveries can
    // wait in instance-owned mailboxes.
    let handler = start(Startup {
        wake: wake_handle(event_loop.create_proxy()),
        display: event_loop.owned_display_handle(),
    })?;

    let popup_pointer =
        PopupPointer::for_display(event_loop.owned_display_handle().display_handle()?.as_raw());
    event_loop.run_app(Adapter {
        #[cfg(target_os = "linux")]
        activation: Default::default(),
        handler,
        popup_pointer,
        transfers: Default::default(),
    })?;
    Ok(())
}

/// A wake handle that owns `proxy`. Owning it, rather than consulting a
/// process-global current runtime, means a delayed worker can never redirect
/// its wake to a later event loop.
pub(crate) fn wake_handle(proxy: EventLoopProxy) -> WakeHandle {
    WakeHandle::from_callback(move || proxy.wake_up())
}
