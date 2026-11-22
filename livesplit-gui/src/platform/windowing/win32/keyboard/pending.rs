//! Keeping key events in message order across reentrant assembly.
//!
//! Assembling a key event peeks at the next queued message, and peeking lets
//! Windows deliver sent messages (from an input method, for example) to the
//! window procedure first. A key event completed by such a nested call would
//! otherwise reach the runner before the one that was being assembled around
//! it. [`PendingEvents`] holds every event started in message order and
//! releases them only once all earlier ones are done.
//!
//! Ported from winit's Windows backend (`PendingEventQueue` in
//! `winit-win32/src/keyboard.rs` at revision 10a1fdb of
//! https://github.com/CryZe/winit, a fork of
//! https://github.com/rust-windowing/winit), which is licensed under the
//! Apache License, Version 2.0. Changes: single-threaded cells replace the
//! mutex and atomic counter, since windows and their procedure live on one
//! thread.
//!
//! The Apache 2.0 license text is in `LICENSE-APACHE`.

use std::cell::{Cell, RefCell};

/// Identifies one started event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token(u32);

struct Entry<T> {
    token: Token,
    /// None while the event is still being assembled.
    event: Option<T>,
}

/// Events in the order their messages arrived. Only used on the UI thread.
pub(crate) struct PendingEvents<T> {
    entries: RefCell<Vec<Entry<T>>>,
    next: Cell<u32>,
}

impl<T> Default for PendingEvents<T> {
    fn default() -> Self {
        Self {
            entries: RefCell::new(Vec::new()),
            next: Cell::new(0),
        }
    }
}

impl<T> PendingEvents<T> {
    /// Start an event, before anything that can reenter assembly.
    pub(crate) fn start(&self) -> Token {
        // Wrapping would take four billion events pending at once.
        let token = Token(self.next.get());
        self.next.set(token.0.wrapping_add(1));
        self.entries.borrow_mut().push(Entry { token, event: None });
        token
    }

    /// Complete the event started as `token`. Returns every event that is
    /// now ready, in order: none while an earlier event is still assembled.
    pub(crate) fn complete(&self, token: Token, event: T) -> Vec<T> {
        let mut entries = self.entries.borrow_mut();
        let mut first = false;

        for (index, entry) in entries.iter_mut().enumerate() {
            if entry.token == token {
                entry.event = Some(event);
                first = index == 0;
                break;
            }
        }

        if first {
            drain(&mut entries)
        } else {
            Vec::new()
        }
    }

    /// Drop the event started as `token` (it produced nothing, or its
    /// message turned out to belong to another event). Returns the events
    /// that are now ready, as for `complete`.
    pub(crate) fn abandon(&self, token: Token) -> Vec<T> {
        let mut entries = self.entries.borrow_mut();
        let first = entries.first().is_some_and(|entry| entry.token == token);
        entries.retain(|entry| entry.token != token);

        if first {
            drain(&mut entries)
        } else {
            Vec::new()
        }
    }
}

/// Take every event once the first one is complete. Events started after it
/// were started by nested calls, which finish (complete or abandon theirs)
/// before control returns to the outer call, so all of them are complete.
fn drain<T>(entries: &mut Vec<Entry<T>>) -> Vec<T> {
    entries
        .drain(..)
        .map(|entry| {
            entry
                .event
                .expect("nested key assembly completes or abandons its events before returning")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nested_event_waits_for_the_one_started_before_it() {
        let pending = PendingEvents::default();
        let outer = pending.start();
        let nested = pending.start();

        assert!(pending.complete(nested, "nested").is_empty());
        assert_eq!(pending.complete(outer, "outer"), ["outer", "nested"]);
    }

    #[test]
    fn abandoning_the_first_event_releases_the_completed_rest() {
        let pending = PendingEvents::default();
        let outer = pending.start();
        let nested = pending.start();

        assert!(pending.complete(nested, "nested").is_empty());
        assert_eq!(pending.abandon(outer), ["nested"]);
        // Abandoning an event that is gone changes nothing.
        assert!(pending.abandon(outer).is_empty());
    }

    #[test]
    fn a_lone_event_is_ready_at_once() {
        let pending = PendingEvents::default();
        let token = pending.start();
        assert_eq!(pending.complete(token, 1), [1]);
    }
}
