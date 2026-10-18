//! Owned event-loop wake target shared by runtime services and native workers.
//!
//! This handle owns no UI state and does not choose when work is ready. Callers
//! publish work and release their locks before waking; the originating event-loop
//! proxy stays captured for the lifetime of the handle and all its clones.

use std::sync::Arc;
use winit::event_loop::EventLoopProxy;

/// A thread-safe wake effect bound to the event loop supplied at construction.
///
/// Clones share one callback allocation. Calling wake allocates nothing and may
/// synchronously enter the event-loop proxy, so callers must release their locks.
#[derive(Clone)]
pub struct WakeHandle(Arc<dyn Fn() + Send + Sync>);

impl WakeHandle {
    pub(crate) fn new(proxy: EventLoopProxy) -> Self {
        // Own the proxy rather than consulting a process-global current runtime:
        // a delayed worker must never redirect work to a later event loop.
        Self::from_callback(move || proxy.wake_up())
    }

    /// Notify the originating runtime after publishing work and releasing locks.
    /// Runtime-provided handles retain their target after other runtimes start;
    /// notification after that target closes follows the proxy's no-op behavior.
    pub fn wake(&self) {
        (self.0)();
    }

    /// Own an injected notification effect without requiring a native event loop.
    /// The effect must return promptly and may run on any calling thread. Avoid
    /// strongly capturing an owner that will retain this handle; use a weak
    /// reference when observing such an owner to keep teardown acyclic.
    pub fn from_callback(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(wake))
    }
}
