//! AppKit delegate ownership and asynchronous native lifecycle replies.
//!
//! Winit deliberately leaves NSApplicationDelegate available to its caller.
//! This session retains that delegate, without replacing another owner's, and
//! confines all Objective-C objects to the main thread. AppKit's process-wide
//! application object is used only here as required by its delegate/reply API.
//! Producers and delayed replies hold weak session references, never UI state.

use crate::{
    GuiResult, WakeHandle, diagnostics,
    host::menu as menu_bar,
    platform::{
        backend::NativeWindow,
        desktop::application::{
            Requests,
            activity::Lease,
            editing as edit_state,
            queue::{Producer, Queue},
        },
        os::macos::application::activity::Activity,
        windowing::NativeWindowOps,
    },
};
use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::ProtocolObject,
};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSApplicationTerminateReply};
use objc2_foundation::{NSArray, NSNotification, NSObject, NSObjectProtocol, NSURL};
use std::{cell::RefCell, io, ptr, rc::Rc};
use winit::{event_loop::EventLoopBuilder, platform::macos::EventLoopBuilderExtMacOS};

mod activity;
mod editing;
mod menus;
pub use editing::WindowObserver;

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LiveSplitGuiApplicationDelegate"]
    #[ivars = Producer]
    struct Delegate;

    // SAFETY: NSObject's inherited implementation satisfies the protocol.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: Each selector has the generated protocol signature. AppKit invokes
    // them on the main thread; callbacks only publish owned, instance-local work.
    unsafe impl NSApplicationDelegate for Delegate {
        // AppKit tracks the whole application across key-window changes and
        // native menu tracking. A window's resign-key signal cannot do that.
        #[unsafe(method(applicationDidBecomeActive:))]
        fn did_become_active(&self, _notification: &NSNotification) {
            self.ivars().activation_changed(true);
        }

        #[unsafe(method(applicationDidResignActive:))]
        fn did_resign_active(&self, _notification: &NSNotification) {
            self.ivars().activation_changed(false);
        }

        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _app: &NSApplication) -> NSApplicationTerminateReply {
            if self.ivars().request_quit() {
                NSApplicationTerminateReply::TerminateLater
            } else {
                NSApplicationTerminateReply::TerminateCancel
            }
        }

        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
            let mut paths = Vec::with_capacity(urls.len());

            for url in urls {
                if url.isFileURL() {
                    if let Some(path) = url.to_file_path() {
                        paths.push(path);
                    } else {
                        diagnostics::report(format_args!(
                            "Cannot convert an application file URL to a filesystem path"
                        ));
                    }
                } else {
                    diagnostics::report(format_args!(
                        "Ignoring an unsupported non-file application URL"
                    ));
                }
            }

            self.ivars().open_files(paths);
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_reopen(&self, _app: &NSApplication, _visible: bool) -> bool {
            self.ivars().reopen();
            // The runner reconciles logical windows before selecting and
            // restoring the timer or its deepest owned confirmation.
            false
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn terminate_after_last_window(&self, _app: &NSApplication) -> bool {
            // Logical window reconciliation already owns the utility's exit.
            false
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker, producer: Producer) -> Retained<Self> {
        // SAFETY: Allocate on the main thread, initialize all Rust ivars first,
        // then invoke NSObject's initializer for this declared subclass.
        unsafe { msg_send![super(Self::alloc(mtm).set_ivars(producer)), init] }
    }
}

/// Main-thread owner of the installed delegate and its instance-local mailbox.
pub struct Session {
    app: Retained<NSApplication>,
    delegate: Retained<Delegate>,
    queue: Rc<Queue>,
    menus: menus::Owner,
    editing: Rc<RefCell<edit_state::State>>,
    activity: Lease<Activity>,
}

impl Session {
    /// This backend installs caller-owned native menu publications.
    pub const fn supports_menu_bar() -> bool {
        true
    }

    /// Suppress winit's English default menu only when the caller provides one.
    pub fn configure_event_loop(builder: &mut EventLoopBuilder, custom_menu: bool) {
        builder.with_default_menu(!custom_menu);
    }

    /// Refresh outside native callbacks. A tracked hierarchy retains its current
    /// publication until the final menu closes and wakes reconciliation.
    pub fn sync_menu(&mut self, menu: Option<&menu_bar::Definition>) {
        self.menus.sync(menu);
    }

    /// Publish only pure focus/capability metadata outside native callbacks.
    pub fn sync_editing(&mut self, editing: Option<edit_state::Publication>) {
        self.editing.borrow_mut().publish(editing);
    }

    /// Sample only at existing UI boundaries; an unchanged lease does no native
    /// work. This does not depend on focus, occlusion or animation requests.
    pub fn sync_background_activity(&mut self, needed: impl FnOnce() -> bool) {
        self.activity.sync(needed(), Activity::begin);
    }

    /// Own an insertion in this winit view's otherwise unmodified responder
    /// chain. The guard must release before its native window is destroyed.
    pub fn observe_window(&self, window: &NativeWindow) -> GuiResult<Option<WindowObserver>> {
        WindowObserver::new(
            window,
            self.editing.clone(),
            Queue::producer(&self.queue),
            self.app.mtm(),
        )
        .map(Some)
    }

    /// Install after creating winit's event loop. Wrong-thread installation or an
    /// existing application delegate is an error; never replace another owner.
    pub fn new(wake: WakeHandle) -> GuiResult<Self> {
        let mtm = MainThreadMarker::new().ok_or_else(|| {
            io::Error::other("AppKit lifecycle installation requires the main thread")
        })?;
        // Winit requires sharedApplication to be accessed only after creating
        // its event loop. run_application establishes that ordering.
        let app = NSApplication::sharedApplication(mtm);

        if app.delegate().is_some() {
            return Err(io::Error::other("The native application already has a delegate").into());
        }

        let queue = Queue::new(wake);
        let delegate = Delegate::new(mtm, Queue::producer(&queue));
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // A host can install the delegate after the application became active.
        // Seed the same FIFO as future notifications, before any windows open.
        if app.isActive() {
            delegate.ivars().activation_changed(true);
        }
        let menus = menus::Owner::new(app.clone(), Queue::producer(&queue));
        Ok(Self {
            app,
            delegate,
            queue,
            menus,
            editing: Rc::default(),
            activity: Lease::default(),
        })
    }

    /// Transfer pending owned requests outside AppKit/content callback borrows.
    pub fn take_requests(&self) -> Requests {
        self.queue.take_requests()
    }

    /// Include replies still scheduled on the main queue when deciding to exit.
    pub fn termination_pending(&self) -> bool {
        self.queue.termination_pending()
    }

    /// Queue the admitted quit's one native reply. Before granting permission,
    /// callers must release native surfaces and finish application cleanup.
    pub fn reply_to_termination(&self, allowed: bool) {
        if !self.queue.queue_reply(allowed) {
            return;
        }

        let queue = MainThreadBound::new(Rc::downgrade(&self.queue), self.app.mtm());
        // A YES reply synchronously posts applicationWillTerminate:. Winit's
        // observer then clears its handler and panics if that handler is still
        // borrowed. Always leave the winit callback before replying; this also
        // avoids entering AppKit's termination machinery from content dispatch.
        DispatchQueue::main().exec_async(move || {
            let mtm =
                MainThreadMarker::new().expect("the main dispatch queue runs on the main thread");
            let Some(queue) = queue.get(mtm).upgrade() else {
                return;
            };

            if queue.finish_reply(allowed) {
                NSApplication::sharedApplication(mtm).replyToApplicationShouldTerminate(allowed);
                // A cancelled native wait with no windows must still let normal
                // reconciliation exit. No timer or continuous polling is needed.
                queue.wake();
            }
        });
    }

    /// Restore the caller-selected live window; the runner selects modal blockers.
    pub fn activate(&self, window: &NativeWindow) {
        window.winit().set_minimized(false);
        window.set_visible(true);
        window.focus_window();
    }

    /// Detach this delegate and invalidate queued replies before resource teardown.
    /// Repeated calls are inert; invoke outside an executing winit handler.
    pub fn shutdown(&mut self) {
        self.activity.clear();
        // Cancelling native tracking can itself invoke menu observers. Make all
        // producers and delayed replies inert before releasing native resources.
        let cancel_termination = self.queue.close();
        self.editing.borrow_mut().close();
        self.menus.shutdown();
        let this = ProtocolObject::<dyn NSApplicationDelegate>::from_ref(&*self.delegate);

        if self
            .app
            .delegate()
            .as_deref()
            .is_some_and(|current| ptr::eq(current, this))
        {
            self.app.setDelegate(None);
        }

        if cancel_termination {
            // Runner teardown runs after winit releases its handler borrow.
            // Invalidate queued main-thread replies before cancelling this wait.
            self.app.replyToApplicationShouldTerminate(false);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}
