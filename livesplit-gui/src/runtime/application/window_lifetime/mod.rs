//! UI-thread ownership of a native window and its retained ancestry.
//!
//! This guard owns references, not native destruction or event-loop pumping. A
//! popup stores its guard after its presentation resources, so those resources
//! release before the window and its parents. New children may only refer to an
//! existing guard; ancestry is immutable and cannot form a reference cycle.

use std::rc::Rc;

#[cfg(test)]
mod tests;

/// `W` is a shared window handle (the backend's reference-counted native
/// window); the guard keeps one handle alive with its ancestry.
pub(crate) struct WindowLifetime<W> {
    retained: Rc<RetainedWindow<W>>,
}

struct RetainedWindow<W> {
    // Rust drops fields in declaration order. Release this window before the
    // ancestry it depends on, including when the last descendant holds the guard.
    window: W,
    _parent: Option<WindowLifetime<W>>,
}

impl<W> WindowLifetime<W> {
    /// Allocate once at actual window creation/parent acquisition, never while
    /// drawing or querying focus. Child acquisition clones an existing guard.
    pub(crate) fn new(window: W, parent: Option<Self>) -> Self {
        Self {
            retained: Rc::new(RetainedWindow {
                window,
                _parent: parent,
            }),
        }
    }

    pub(crate) fn window(&self) -> &W {
        &self.retained.window
    }
}

impl<W> Clone for WindowLifetime<W> {
    fn clone(&self) -> Self {
        // Only the guard is shared; neither the native window nor its ancestry
        // is copied, and no child reference is ever stored back into a parent.
        Self {
            retained: self.retained.clone(),
        }
    }
}
