//! Waking the event loop from any thread.
//!
//! [`WakeTarget`] owns a hidden message-only window on the UI thread. Wake
//! handles post a message to it, and its window procedure calls the event
//! loop back. A window rather than a thread message is needed because the
//! modal loops Windows runs while the user moves or resizes a window, or while
//! a menu is open, dispatch window messages but drop thread messages.
//!
//! Wakes coalesce: at most one wake message is in the queue at a time, so a
//! busy background thread cannot flood the queue (Windows limits it to 10,000
//! messages). This module owns only that delivery; what a wake means is the
//! handler's business.

use crate::{
    GuiResult, WakeHandle, diagnostics,
    platform::windowing::win32::window::class::{self, instance},
};
use std::{
    io, ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW,
            HWND_MESSAGE, PostMessageW, SetWindowLongPtrW, WM_APP, WM_NCDESTROY,
        },
    },
    w,
};

/// The message-only window's class.
const CLASS: windows_sys::core::PCWSTR = w!("LiveSplitOne.Wake");

/// The wake message. `WM_APP` and above are free for applications to use
/// within their own window classes.
const WAKE_MESSAGE: u32 = WM_APP;

/// The UI thread's end of a wake: the window's user data, owned by the
/// window from `WakeTarget::new` until `WM_NCDESTROY`.
struct Receiver {
    shared: Arc<Shared>,
    on_wake: Box<dyn Fn()>,
}

/// The state wake handles share across threads.
struct Shared {
    /// The target window, as an integer because HWNDs are raw pointers and
    /// not `Send`. None once the target is gone, so no late wake reaches a
    /// destroyed (or reused) window handle. The lock is held only while
    /// posting, which never blocks.
    window: Mutex<Option<isize>>,
    /// Whether a wake message is queued and not yet handled.
    pending: AtomicBool,
}

impl Shared {
    fn wake(&self) {
        // Only the first wake since the last delivery posts a message.
        if self.pending.swap(true, Ordering::AcqRel) {
            return;
        }

        let window = self
            .window
            .lock()
            .expect("an earlier panic left the wake target's lock poisoned");

        let Some(window) = *window else {
            return;
        };

        // SAFETY: The lock guarantees the target window has not been
        // destroyed yet (see `WakeTarget::drop`). PostMessageW may be called
        // from any thread and only queues the message.
        if unsafe { PostMessageW(window as HWND, WAKE_MESSAGE, 0, 0) } == 0 {
            // A full queue drops the wake; let the next one try again rather
            // than suppressing all future wakes.
            self.pending.store(false, Ordering::Release);
            diagnostics::report(format_args!(
                "[event loop] Cannot post a wake message: {}",
                io::Error::last_os_error()
            ));
        }
    }
}

/// The UI thread's end of the wakes: owns the message-only window.
pub(crate) struct WakeTarget {
    window: HWND,
    shared: Arc<Shared>,
}

impl WakeTarget {
    /// Create the target on this (the UI) thread. `on_wake` runs on this
    /// thread for each delivered wake, from inside the message dispatch.
    pub(crate) fn new(on_wake: impl Fn() + 'static) -> GuiResult<Self> {
        class::register(CLASS, Some(wake_procedure))?;

        let shared = Arc::new(Shared {
            window: Mutex::new(None),
            pending: AtomicBool::new(false),
        });

        // SAFETY: The class is registered with `wake_procedure`. HWND_MESSAGE
        // makes a message-only window: never shown, never enumerated and not
        // a broadcast target. No creation parameter is passed; the receiver
        // is attached below, once creation can no longer fail, so its
        // ownership never depends on how far a failed creation got.
        let window = unsafe {
            CreateWindowExW(
                0,
                CLASS,
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                instance(),
                ptr::null(),
            )
        };

        if window.is_null() {
            return Err(io::Error::last_os_error().into());
        }

        let receiver = Box::new(Receiver {
            shared: shared.clone(),
            on_wake: Box::new(on_wake),
        });

        // SAFETY: The window is ours, on this thread, and has no user data
        // yet. It owns the receiver from here on and releases it in
        // WM_NCDESTROY. No wake can arrive before this: the handles cannot
        // post until the window is published to `shared` below.
        unsafe {
            SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(receiver) as isize);
        }

        *shared
            .window
            .lock()
            .expect("the wake target's lock is new and unpoisoned") = Some(window as isize);

        Ok(Self { window, shared })
    }

    /// A handle any thread can use to wake this loop. It holds no reference
    /// to the loop itself, so it may outlive it; wakes after the target is
    /// gone do nothing.
    pub(crate) fn handle(&self) -> WakeHandle {
        let shared = self.shared.clone();
        WakeHandle::from_callback(move || shared.wake())
    }

    /// Post the same coalesced wake from the UI thread without allocating a
    /// cross-thread handle for each paint in a native move/resize loop.
    pub(crate) fn notify(&self) {
        self.shared.wake();
    }
}

impl Drop for WakeTarget {
    fn drop(&mut self) {
        // Detach the handles first: once the lock is released here, no
        // thread can post to the window being destroyed.
        *self
            .shared
            .window
            .lock()
            .expect("an earlier panic left the wake target's lock poisoned") = None;

        // SAFETY: The window is ours and lives on this thread. Destroying it
        // releases the receiver in WM_NCDESTROY and discards queued wakes.
        if unsafe { DestroyWindow(self.window) } == 0 {
            diagnostics::report(format_args!(
                "[event loop] Cannot destroy the wake window: {}",
                io::Error::last_os_error()
            ));
        }
    }
}

unsafe extern "system" fn wake_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCDESTROY => {
            // SAFETY: The user data is null or the receiver attached in
            // `WakeTarget::new`, which this last message releases once.
            unsafe {
                let receiver = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut Receiver;

                if !receiver.is_null() {
                    drop(Box::from_raw(receiver));
                }
            }
        }
        WAKE_MESSAGE => {
            // SAFETY: The user data is the receiver owned by this window,
            // used only on its thread; only WM_NCDESTROY releases it, so it
            // outlives this message.
            let receiver =
                unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Receiver).as_ref() };

            if let Some(receiver) = receiver {
                // Clear before calling back: a wake sent while the handler
                // runs must post again, or its work would wait for the next
                // unrelated message.
                receiver.shared.pending.store(false, Ordering::Release);
                (receiver.on_wake)();
            }

            return 0;
        }
        _ => {}
    }

    // SAFETY: Default processing for this thread's own window.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
