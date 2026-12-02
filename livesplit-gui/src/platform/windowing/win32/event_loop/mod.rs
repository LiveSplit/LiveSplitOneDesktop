//! The Win32 backend's event loop behind the backend contract.
//!
//! [`run`] owns the handler and drives it from a message loop on the calling
//! thread, which becomes the UI thread. [`EventLoop`] is the state the window
//! procedures share with the loop: the handler, events waiting for it, the
//! exit request and the wait deadline. Windows reach it through a weak
//! reference in their state.
//!
//! Windows sends messages synchronously from inside many API calls, so a
//! window event can arrive while the handler is already running (creating a
//! window from a callback sends its size and focus messages at once). The
//! handler is never reentered: such events wait in a queue and are delivered,
//! in order, right after the running callback returns. Panics in the handler
//! are caught at the window procedure boundary (unwinding through Windows is
//! not allowed) and resumed from [`run`] once Windows has returned.
//!
//! This module owns the loop's order of work only: dispatch the queued
//! messages, tell the handler it is about to wait, then wait. Message
//! translation is `procedure`'s, waiting is `wait`'s and cross-thread wakes
//! are `wake`'s.

pub(crate) mod failure_run;
pub(crate) mod wait;
pub(crate) mod wake;

use crate::{
    GuiResult, WakeHandle, WindowId, WindowTheme, diagnostics,
    platform::windowing::{
        DragEvent, EventHandler, EventLoopOps, PopupSpec, WindowEvent, WindowSpec,
        win32::{
            NativeWindow,
            event_loop::{wait::Timer, wake::WakeTarget},
            keyboard::LayoutCache,
            window::{
                self, class,
                procedure::{CLASS, window_procedure},
                theme,
            },
        },
    },
};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::VecDeque,
    io, mem,
    panic::{self, AssertUnwindSafe},
    ptr,
    rc::{Rc, Weak},
    time::Instant,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, GetLastError},
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            SetProcessDpiAwarenessContext,
        },
        WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage, WM_PAINT, WM_QUIT,
        },
    },
};

/// An event waiting for the handler.
enum Pending {
    Window(WindowId, WindowEvent),
    Activation(bool),
    Wake,
}

/// The event loop's shared state. Only ever used on the UI thread.
pub(crate) struct EventLoop {
    /// A weak reference to this loop, for the windows it creates.
    this: Weak<EventLoop>,
    /// The handler, borrowed for the duration of each callback. None before
    /// the loop starts and after it ends, when events are dropped.
    handler: RefCell<Option<Box<dyn EventHandler>>>,
    /// Events that arrived while the handler was running.
    pending: RefCell<VecDeque<Pending>>,
    // WM_ACTIVATEAPP can reach multiple HWNDs in this loop for one switch.
    // Keep one transition in message order, including during nested callbacks.
    active: Cell<bool>,
    /// Windows is pumping messages during a move, resize or OLE drag. Keep
    /// scheduling frames for every window, including a running timer.
    in_native_drag: Cell<bool>,
    /// A handler panic, to resume once Windows has returned to the loop.
    panic: RefCell<Option<Box<dyn Any + Send>>>,
    exit: Cell<bool>,
    deadline: Cell<Option<Instant>>,
    timer: Option<Timer>,
    /// The keyboard layouts seen so far, shared by the loop's windows.
    keyboard_layouts: RefCell<LayoutCache>,
    /// The message-only window wakes are posted to. Wakes still queued when
    /// the loop is dropped are discarded with that window.
    wake: WakeTarget,
    /// Every field uses this STA's single TSF activation.
    pub(crate) text_services: Option<Rc<crate::tsf::live::ThreadManager>>,
    /// This thread's COM apartment, for DirectManipulation, if it is
    /// single-threaded. Shared with every window's touchpad viewport, so the
    /// apartment is left only after the last COM object that needs it is
    /// released, even if a window outlives the loop.
    com: Option<Rc<ComApartment>>,
}

/// The UI thread's membership in a single-threaded COM apartment, which
/// DirectManipulation needs. Left again when the last holder drops it.
///
/// Holders are the event loop and each window's touchpad viewport, which
/// declares it after its COM interfaces so they are released first. All of
/// them live on the UI thread (`Rc`), so the apartment is left on the thread
/// that entered it.
pub(crate) struct ComApartment(());

impl ComApartment {
    /// Enter the apartment, or None (after reporting why) if this thread is
    /// already in the multithreaded one; touchpad scrolling then falls back
    /// to the system's wheel messages.
    fn enter() -> Option<Rc<Self>> {
        // SAFETY: Initializes COM for this thread; a success (including
        // S_FALSE, already initialized as single-threaded) is balanced by
        // `drop` on the same thread, since `Rc` cannot leave it.
        let result = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };

        if let Err(error) = result.ok() {
            diagnostics::report(format_args!(
                "[window] The UI thread is not in a single-threaded COM apartment, so precision touchpads scroll through wheel messages: {error}"
            ));
            return None;
        }

        Some(Rc::new(Self(())))
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        // SAFETY: Balances the successful initialization in `enter`, on the
        // same thread (see the type's documentation).
        unsafe { CoUninitialize() };
    }
}

impl EventLoop {
    fn new() -> GuiResult<Rc<Self>> {
        class::register(CLASS, Some(window_procedure))?;
        let com = ComApartment::enter();
        let text_services = com.clone().and_then(|apartment| {
            match crate::tsf::live::ThreadManager::new(apartment) {
                Ok(manager) => Some(manager),
                Err(error) => {
                    diagnostics::report(format_args!(
                        "[tsf] Could not start Windows text services: {error}"
                    ));
                    None
                }
            }
        });

        // `Rc::new_cyclic` cannot fail, so build the fallible wake target
        // first; its callback reaches the loop through a weak reference that
        // is filled in by `new_cyclic`.
        let this = Rc::new(RefCell::new(Weak::<Self>::new()));
        let wake_target = {
            let this = this.clone();
            WakeTarget::new(move || {
                if let Some(event_loop) = this.borrow().upgrade() {
                    event_loop.deliver_pending(Pending::Wake);
                }
            })?
        };

        let event_loop = Rc::new_cyclic(|weak| Self {
            this: weak.clone(),
            handler: RefCell::new(None),
            pending: RefCell::new(VecDeque::new()),
            active: Cell::new(false),
            in_native_drag: Cell::new(false),
            panic: RefCell::new(None),
            exit: Cell::new(false),
            deadline: Cell::new(None),
            timer: Timer::new(),
            // Read before any key can be typed; see `with_current_layout`.
            keyboard_layouts: RefCell::new(LayoutCache::with_current_layout()),
            wake: wake_target,
            text_services,
            com,
        });
        *this.borrow_mut() = Rc::downgrade(&event_loop);
        Ok(event_loop)
    }

    /// This thread's single-threaded COM apartment, which windows need for
    /// touchpad scrolling through DirectManipulation, if it has one.
    pub(crate) fn com_apartment(&self) -> Option<Rc<ComApartment>> {
        self.com.clone()
    }

    /// The keyboard layouts the loop's windows translate keys with. Borrow
    /// them only for a lookup: never across a call that may run the window
    /// procedure.
    pub(crate) fn keyboard_layouts(&self) -> &RefCell<LayoutCache> {
        &self.keyboard_layouts
    }

    /// Deliver a window event to the handler now, or after the running
    /// callback if the handler is busy.
    pub(crate) fn deliver(&self, window: WindowId, event: WindowEvent) {
        let nested_paint =
            self.in_native_drag.get() && matches!(event, WindowEvent::RedrawRequested);
        self.deliver_pending(Pending::Window(window, event));

        if nested_paint {
            // The outer loop normally calls about_to_wait after WM_PAINT.
            // Here it cannot do so until the drag ends. A coalesced wake
            // runs the same frame scheduler after this dispatch unwinds:
            // it rearms native readiness or a deadline only if content
            // still needs it. A stationary, idle window stays asleep.
            self.wake.notify();
        }
    }

    /// Let Windows own capture, snapping and keyboard tracking. Only the
    /// scheduling opportunity normally supplied by our outer loop changes.
    pub(crate) fn run_native_drag<T>(&self, default_processing: impl FnOnce() -> T) -> T {
        let previous = self.in_native_drag.replace(true);
        // The initiating input may already have dirtied a window before
        // the outer loop had a chance to ask for its first frame.
        self.wake.notify();
        let result = default_processing();
        // Default processing returns on cancellation and window destruction,
        // too. A nested command restores the scope that was already active.
        self.in_native_drag.set(previous);
        result
    }

    pub(crate) fn activation_changed(&self, active: bool) {
        if self.active.replace(active) != active {
            self.deliver_pending(Pending::Activation(active));
        }
    }

    pub(crate) fn drag_target(&self, window: WindowId, event: DragEvent<'_>) {
        // A nested OLE call cannot edit a tree already borrowed by its own
        // handler. Decline immediately rather than apply an unreported drop.
        let Ok(mut slot) = self.handler.try_borrow_mut() else {
            return;
        };
        if let Some(handler) = slot.as_deref_mut() {
            self.guard(|| handler.drag_target(self, window, event));
            self.deliver_queued(handler);
        }
    }

    fn deliver_pending(&self, event: Pending) {
        // The handler is busy: this message was sent from inside one of its
        // callbacks. The callback's caller delivers the queue afterwards.
        let Ok(mut handler) = self.handler.try_borrow_mut() else {
            self.pending.borrow_mut().push_back(event);
            return;
        };

        let Some(handler) = handler.as_deref_mut() else {
            // Before the loop starts and after it ended, there is no one to
            // tell; window messages sent while windows are destroyed during
            // teardown end up here.
            return;
        };

        self.call(handler, event);
        self.deliver_queued(handler);
    }

    /// Run a lifecycle callback, then the events it caused.
    fn lifecycle(&self, callback: impl FnOnce(&mut dyn EventHandler, &EventLoop)) {
        let mut handler = self
            .handler
            .try_borrow_mut()
            .expect("lifecycle callbacks run from the loop itself, never inside a callback");

        let Some(handler) = handler.as_deref_mut() else {
            return;
        };

        self.guard(|| callback(handler, self));
        self.deliver_queued(handler);
    }

    fn deliver_queued(&self, handler: &mut dyn EventHandler) {
        // Pop one at a time: delivering an event may queue more.
        loop {
            let Some(event) = self.pending.borrow_mut().pop_front() else {
                break;
            };

            self.call(handler, event);
        }
    }

    fn call(&self, handler: &mut dyn EventHandler, event: Pending) {
        self.guard(|| match event {
            Pending::Window(window, event) => handler.window_event(self, window, event),
            Pending::Activation(active) => handler.activation_changed(active),
            Pending::Wake => handler.wake(self),
        });
    }

    /// Run `callback` unless the handler already panicked, catching a panic
    /// so it can be resumed outside the window procedure. After a panic the
    /// loop exits and drops further events, as the handler's state may be
    /// inconsistent.
    fn guard(&self, callback: impl FnOnce()) {
        if self.panic.borrow().is_some() {
            return;
        }

        if let Err(payload) = panic::catch_unwind(AssertUnwindSafe(callback)) {
            *self.panic.borrow_mut() = Some(payload);
            self.exit.set(true);
        }
    }

    /// Resume a handler panic now that no Windows frame is on the stack.
    fn resume_panic(&self) {
        if let Some(payload) = self.panic.borrow_mut().take() {
            panic::resume_unwind(payload);
        }
    }

    /// Dispatch the messages queued for this thread, stopping early after a
    /// paint (see below), an exit request or a panic.
    fn dispatch_messages(&self) {
        // SAFETY: MSG is plain data that PeekMessageW fills before use.
        let mut message: MSG = unsafe { mem::zeroed() };

        loop {
            // SAFETY: `message` is writable; a null window retrieves messages
            // for every window of this thread and thread messages.
            if unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) } == 0 {
                break;
            }

            if message.message == WM_QUIT {
                // Nothing in the GUI posts WM_QUIT, but a library or system
                // component may, and it must still end the loop.
                self.exit.set(true);
                break;
            }

            // SAFETY: `message` was just retrieved for this thread.
            // TranslateMessage generates character messages from key
            // messages; DispatchMessageW calls the window procedure.
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }

            // Windows only retrieves WM_PAINT once nothing else is queued,
            // so a paint ends a batch of input. Returning to the handler
            // before the next paint lets it schedule work between frames
            // instead of starving `about_to_wait` while it animates.
            if message.message == WM_PAINT || self.exit.get() || self.panic.borrow().is_some() {
                break;
            }
        }
    }

    fn run_until_exit(&self) {
        loop {
            self.dispatch_messages();
            self.resume_panic();

            if self.exit.get() {
                break;
            }

            self.lifecycle(|handler, event_loop| handler.about_to_wait(event_loop));
            self.resume_panic();

            if self.exit.get() {
                break;
            }

            wait::for_messages(self.timer.as_ref(), self.deadline.get());
        }
    }
}

impl HasDisplayHandle for EventLoop {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

impl EventLoopOps for EventLoop {
    fn create_window(&self, spec: &WindowSpec<'_>) -> GuiResult<NativeWindow> {
        window::create_window(self.this.clone(), spec)
    }

    fn create_popup(
        &self,
        spec: &PopupSpec,
        parent: &NativeWindow,
    ) -> GuiResult<Option<NativeWindow>> {
        window::create_popup(self.this.clone(), spec, parent).map(Some)
    }

    fn exit(&self) {
        self.exit.set(true);
    }

    fn wait_until(&self, deadline: Option<Instant>) {
        self.deadline.set(deadline);
    }

    fn system_theme(&self) -> Option<WindowTheme> {
        theme::system_theme()
    }

    fn waker(&self) -> WakeHandle {
        self.wake.handle()
    }

    #[cfg(test)]
    fn exiting(&self) -> bool {
        self.exit.get()
    }
}

/// Windows has a single display connection that needs no handle, so
/// presentation is created without one.
///
/// Only the presentation lifecycle test copies it, to create its second,
/// software context from the display it was started with; production code
/// has one owner and needs no copies.
#[cfg_attr(test, derive(Clone))]
pub(crate) struct OwnedDisplay;

impl HasDisplayHandle for OwnedDisplay {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

/// What the backend provides before its event loop starts.
pub(crate) struct Startup {
    /// Wakes this event loop from any thread.
    pub(crate) wake: WakeHandle,
    /// The display connection to create presentation with.
    pub(crate) display: OwnedDisplay,
}

/// Create the event loop on this thread, let `start` set up the handler with
/// what the backend provides, and run until the handler exits.
///
/// `_custom_menu` is for platforms with an application menu bar; Windows has
/// none (`platform::desktop::application::Session::supports_menu_bar` is false), so
/// there is nothing to configure. Errors from creating the loop or from
/// `start` are returned. The handler, and with it every window, is dropped
/// before this returns; a handler panic is resumed after that.
pub(crate) fn run<H: EventHandler + 'static>(
    _custom_menu: bool,
    start: impl FnOnce(Startup) -> GuiResult<H>,
) -> GuiResult<()> {
    become_dpi_aware();

    let event_loop = EventLoop::new()?;
    let handler = start(Startup {
        wake: event_loop.waker(),
        display: OwnedDisplay,
    })?;
    *event_loop.handler.borrow_mut() = Some(Box::new(handler));

    // Windows has no suspension, so surfaces are ready from the start, and
    // the loop never takes them away again.
    event_loop.lifecycle(|handler, event_loop| handler.resumed(event_loop));
    event_loop.lifecycle(|handler, event_loop| handler.surfaces_ready(event_loop));
    event_loop.resume_panic();

    // Drop the handler even when unwinding, while the loop's state (the wake
    // target and the window class) still exists for the windows it destroys.
    struct Teardown<'a>(&'a EventLoop);

    impl Drop for Teardown<'_> {
        fn drop(&mut self) {
            let handler = self.0.handler.borrow_mut().take();
            drop(handler);
            self.0.pending.borrow_mut().clear();
        }
    }

    let teardown = Teardown(&event_loop);
    event_loop.run_until_exit();
    drop(teardown);
    event_loop.resume_panic();
    Ok(())
}

/// [`run`] for desktop tests. The backend runs on any thread (the calling
/// thread becomes the UI thread), so this is `run` without a menu bar; it
/// exists so tests name the same entry point on every backend.
#[cfg(test)]
pub(crate) fn run_on_test_thread<H: EventHandler + 'static>(
    start: impl FnOnce(Startup) -> GuiResult<H>,
) -> GuiResult<()> {
    run(false, start)
}

/// Make this process per-monitor DPI aware (version 2), so windows are not
/// bitmap-scaled by the system and receive WM_DPICHANGED with non-client
/// areas that scale themselves. Version 1, where title bars stay at the
/// primary monitor's scale, is the fallback should Windows refuse version 2
/// for any reason other than an awareness already set. The function and
/// version 2 both arrived in Windows 10 version 1703, the backend's minimum,
/// so no older API (`SetProcessDpiAwareness`) is tried.
///
/// The awareness is process-wide and can be set only once, so a later call
/// (another event loop in the same process, or a manifest that already set
/// it) fails with access denied, which is expected.
fn become_dpi_aware() {
    // SAFETY: Sets this process's awareness; takes no pointers.
    if unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } != 0 {
        return;
    }

    // SAFETY: Reads this thread's error from the failed call above.
    if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
        return;
    }

    // SAFETY: As above.
    if unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE) } == 0 {
        diagnostics::report(format_args!(
            "[event loop] Cannot make the process DPI aware; windows will be scaled by the system: {}",
            io::Error::last_os_error()
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A handler that records what it sees and, while handling the first
    /// event, delivers another one, as a window created from inside a
    /// callback does.
    struct Recorder {
        event_loop: Weak<EventLoop>,
        seen: Rc<RefCell<Vec<WindowEvent>>>,
        activations: Rc<RefCell<Vec<bool>>>,
        wakes: Rc<Cell<usize>>,
    }

    impl EventHandler for Recorder {
        fn resumed(&mut self, _: &EventLoop) {}

        fn surfaces_ready(&mut self, _: &EventLoop) {}

        fn surfaces_lost(&mut self) {}

        fn about_to_wait(&mut self, _: &EventLoop) {}

        fn activation_changed(&mut self, active: bool) {
            self.activations.borrow_mut().push(active);
        }

        fn window_event(&mut self, _: &EventLoop, window: WindowId, event: WindowEvent) {
            if event == WindowEvent::Moved {
                let event_loop = self.event_loop.upgrade().unwrap();
                event_loop.deliver(window, WindowEvent::Focused(true));
                // The owner and popup can both receive the activation message
                // while the callback that shows them still holds the handler.
                event_loop.activation_changed(true);
                event_loop.activation_changed(true);
                // The nested event must not have been handled yet.
                assert_eq!(*self.seen.borrow(), []);
                assert!(self.activations.borrow().is_empty());
            }

            self.seen.borrow_mut().push(event);
        }

        fn wake(&mut self, _: &EventLoop) {
            self.wakes.set(self.wakes.get() + 1);
        }

        fn key_binding(&mut self, _: &EventLoop, _: WindowId, _: &str) {}
    }

    #[test]
    fn events_sent_during_a_callback_are_delivered_after_it_in_order() {
        let event_loop = EventLoop::new().unwrap();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let activations = Rc::new(RefCell::new(Vec::new()));
        *event_loop.handler.borrow_mut() = Some(Box::new(Recorder {
            event_loop: Rc::downgrade(&event_loop),
            seen: seen.clone(),
            activations: activations.clone(),
            wakes: Rc::default(),
        }));

        let window = WindowId::from_raw(1);
        event_loop.deliver(window, WindowEvent::Moved);
        // Escape can return focus to the owner without an intervening app
        // transition. Switching to the game then deactivates the app once.
        event_loop.deliver(window, WindowEvent::Focused(false));
        event_loop.deliver(window, WindowEvent::Focused(true));
        event_loop.activation_changed(false);
        event_loop.activation_changed(false);

        assert_eq!(
            *seen.borrow(),
            [
                WindowEvent::Moved,
                WindowEvent::Focused(true),
                WindowEvent::Focused(false),
                WindowEvent::Focused(true),
            ]
        );
        assert_eq!(*activations.borrow(), [true, false]);
        assert!(event_loop.pending.borrow().is_empty());
    }

    #[test]
    fn paints_share_one_scheduler_wake_only_while_windows_tracks_bounds() {
        let event_loop = EventLoop::new().unwrap();
        let wakes = Rc::new(Cell::new(0));
        *event_loop.handler.borrow_mut() = Some(Box::new(Recorder {
            event_loop: Rc::downgrade(&event_loop),
            seen: Rc::default(),
            activations: Rc::default(),
            wakes: wakes.clone(),
        }));
        let paint = |id| event_loop.deliver(WindowId::from_raw(id), WindowEvent::RedrawRequested);
        let drain = || {
            event_loop.dispatch_messages();
            wakes.replace(0)
        };

        paint(1);
        assert_eq!(drain(), 0);
        event_loop.run_native_drag(|| {
            assert_eq!(drain(), 1);
            event_loop.run_native_drag(|| paint(1));
            paint(2);
            assert_eq!(drain(), 1);
            paint(2);
            assert_eq!(drain(), 1);
            assert_eq!(drain(), 0);
        });
        paint(1);
        assert_eq!(drain(), 0);
    }

    #[test]
    fn events_without_a_handler_are_dropped() {
        let event_loop = EventLoop::new().unwrap();

        event_loop.deliver(WindowId::from_raw(1), WindowEvent::Moved);

        assert!(event_loop.pending.borrow().is_empty());
    }

    struct Panicking;

    impl EventHandler for Panicking {
        fn resumed(&mut self, _: &EventLoop) {}

        fn surfaces_ready(&mut self, _: &EventLoop) {}

        fn surfaces_lost(&mut self) {}

        fn about_to_wait(&mut self, _: &EventLoop) {}

        fn window_event(&mut self, _: &EventLoop, _: WindowId, _: WindowEvent) {
            panic!("handler failure");
        }

        fn wake(&mut self, _: &EventLoop) {}

        fn key_binding(&mut self, _: &EventLoop, _: WindowId, _: &str) {}
    }

    #[test]
    fn handler_panics_are_held_for_the_loop_and_end_it() {
        let event_loop = EventLoop::new().unwrap();
        *event_loop.handler.borrow_mut() = Some(Box::new(Panicking));

        event_loop.deliver(WindowId::from_raw(1), WindowEvent::Moved);
        assert!(event_loop.exit.get());

        let resumed = panic::catch_unwind(AssertUnwindSafe(|| event_loop.resume_panic()));
        let payload = resumed.expect_err("the held panic must resume");
        assert_eq!(payload.downcast_ref::<&str>(), Some(&"handler failure"));
    }
}
