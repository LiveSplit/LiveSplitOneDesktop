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
        application::Session as NativeApplication,
        windowing::{EventHandler, EventLoopOps, PopupSpec, WindowSpec},
        winit::{NativeWindow, definition, handler::Adapter},
    },
};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle};
use std::time::Instant;
use winit::event_loop::{
    ActiveEventLoop, ControlFlow, EventLoop as WinitEventLoop, EventLoopBuilder, EventLoopProxy,
    OwnedDisplayHandle,
};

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
        wake_handle(self.0.create_proxy())
    }

    #[cfg(all(test, target_os = "windows"))]
    fn exiting(&self) -> bool {
        self.0.exiting()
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

/// [`run`] for the Windows desktop tests, which run on the test harness's
/// threads. winit refuses event loops off the main thread unless told
/// otherwise.
#[cfg(all(test, target_os = "windows"))]
pub(crate) fn run_on_test_thread<H: EventHandler + 'static>(
    start: impl FnOnce(Startup) -> GuiResult<H>,
) -> GuiResult<()> {
    let mut builder = WinitEventLoop::builder();
    winit::platform::windows::EventLoopBuilderExtWindows::with_any_thread(&mut builder, true);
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

    event_loop.run_app(Adapter(handler))?;
    Ok(())
}

/// A wake handle that owns `proxy`. Owning it, rather than consulting a
/// process-global current runtime, means a delayed worker can never redirect
/// its wake to a later event loop.
pub(crate) fn wake_handle(proxy: EventLoopProxy) -> WakeHandle {
    WakeHandle::from_callback(move || proxy.wake_up())
}
