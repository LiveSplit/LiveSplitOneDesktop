//! UI-thread mailbox and one outstanding native termination exchange.
//!
//! Producers retain weak references, not the consumer or application. Release
//! every borrow before waking or replying through native APIs. Queue storage is
//! allocated only for delivered requests; an empty drain does no allocation.

use crate::{
    WakeHandle,
    host::menu as menu_bar,
    input::Navigation,
    platform::desktop::application::{Request, Requests, editing, window_target},
};
use std::{
    cell::RefCell,
    mem,
    path::PathBuf,
    rc::{Rc, Weak},
};

#[cfg(test)]
mod tests;

enum Termination {
    Idle,
    Requested,
    ReplyQueued(bool),
}

struct Open {
    requests: Requests,
    termination: Termination,
}

/// UI-thread consumer whose closed state permanently invalidates all producers.
pub struct Queue {
    // None is permanently closed; queued callbacks cannot revive a later loop.
    state: RefCell<Option<Open>>,
    wake: WakeHandle,
}

/// A non-owning callback target; delivery after consumer teardown is inert.
#[derive(Clone)]
pub struct Producer(Weak<Queue>);

impl Queue {
    /// Bind delivery to this runtime's wake target without invoking it yet.
    pub fn new(wake: WakeHandle) -> Rc<Self> {
        Rc::new(Self {
            state: RefCell::new(Some(Open {
                requests: Requests::new(),
                termination: Termination::Idle,
            })),
            wake,
        })
    }

    /// Lend publication authority without retaining the consumer's lifetime.
    pub fn producer(this: &Rc<Self>) -> Producer {
        Producer(Rc::downgrade(this))
    }

    /// Transfer one arrival-ordered batch; empty or closed drains allocate nothing.
    pub fn take_requests(&self) -> Requests {
        let mut state = self.state.borrow_mut();

        match state.as_mut() {
            Some(open) if !open.requests.is_empty() => mem::take(&mut open.requests),
            _ => Requests::new(),
        }
    }

    /// Keep the event loop alive through the actual native reply, not only the
    /// application decision. A permanently closed queue has no outstanding wait.
    pub fn termination_pending(&self) -> bool {
        self.state
            .borrow()
            .as_ref()
            .is_some_and(|open| !matches!(open.termination, Termination::Idle))
    }

    /// Schedule at most one reply for an admitted quit. False rejects duplicate,
    /// unsolicited or closed-session replies before a native callback is queued.
    pub fn queue_reply(&self, allowed: bool) -> bool {
        let mut state = self.state.borrow_mut();
        let Some(open) = state.as_mut() else {
            return false;
        };

        if !matches!(open.termination, Termination::Requested) {
            return false;
        }

        open.termination = Termination::ReplyQueued(allowed);
        true
    }

    /// Consume a scheduled reply before calling native code that can reenter.
    /// A closed session makes its previously scheduled callbacks inert.
    pub fn finish_reply(&self, allowed: bool) -> bool {
        let mut state = self.state.borrow_mut();
        let Some(open) = state.as_mut() else {
            return false;
        };

        if !matches!(open.termination, Termination::ReplyQueued(value) if value == allowed) {
            return false;
        }

        open.termination = Termination::Idle;
        true
    }

    /// Close before native resource teardown; return whether AppKit needs a
    /// cancellation reply. Drop owned paths outside the dynamic borrow.
    pub fn close(&self) -> bool {
        let closed = self.state.borrow_mut().take();
        closed.is_some_and(|open| !matches!(open.termination, Termination::Idle))
    }

    /// Notify only after releasing mailbox borrows; the callback may reenter.
    pub fn wake(&self) {
        self.wake.wake();
    }
}

impl Producer {
    /// True includes coalescing with an existing exchange; the native caller
    /// should defer termination. False means there is no live consumer.
    pub fn request_quit(&self) -> bool {
        let Some(queue) = self.0.upgrade() else {
            return false;
        };

        let should_wake = {
            let mut state = queue.state.borrow_mut();
            let Some(open) = state.as_mut() else {
                return false;
            };

            if matches!(open.termination, Termination::Idle) {
                open.termination = Termination::Requested;
                open.requests.push_back(Request::Quit);
                true
            } else {
                false
            }
        };

        if should_wake {
            queue.wake();
        }

        true
    }

    /// Transfer an owned file batch; empty batches do not wake the runtime.
    pub fn open_files(&self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.publish(Request::OpenFiles(paths));
        }
    }

    /// Observe application ownership; unlike a reopen this never raises a window.
    pub fn activation_changed(&self, active: bool) {
        self.publish(Request::Activation(active));
    }

    /// Request activation without selecting or retaining application content.
    pub fn reopen(&self) {
        self.publish(Request::Reopen);
    }

    /// Queue the immutable identity captured by the originating native item.
    pub fn menu_command(&self, command: menu_bar::Command) {
        self.publish(Request::Menu(command));
    }

    /// Retain the originating editor's weak lease, independently of app commands.
    pub fn edit(&self, request: editing::Request) {
        self.publish(Request::Edit(request));
    }

    /// Capture the responder's original window without retaining its lifetime.
    pub fn close_window(&self, request: window_target::Request) {
        self.publish(Request::Close(request));
    }

    /// Resolve the native window again on delivery. A retained menu or
    /// swipe callback must never navigate a replacement editor.
    pub fn navigate(&self, target: window_target::Request, direction: Navigation) {
        self.publish(Request::Navigate(target, direction));
    }

    /// Reconcile after menu tracking ends, even if no command was selected.
    /// Closed consumers ignore the notification just like late deliveries.
    pub fn wake(&self) {
        if let Some(queue) = self.0.upgrade() {
            let open = queue.state.borrow().is_some();

            if open {
                queue.wake();
            }
        }
    }

    fn publish(&self, request: Request) {
        let Some(queue) = self.0.upgrade() else {
            return;
        };
        {
            let mut state = queue.state.borrow_mut();
            let Some(open) = state.as_mut() else { return };
            open.requests.push_back(request);
        }
        queue.wake();
    }
}
