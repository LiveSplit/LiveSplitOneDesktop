//! Owned event-loop wake target shared by runtime services and native workers.
//!
//! This handle owns no UI state and does not choose when work is ready. Callers
//! publish work and release their locks before waking; the originating event-loop
//! proxy stays captured even if another runtime later installs a global proxy.

use std::sync::Arc;
use winit::event_loop::EventLoopProxy;

/// A thread-safe wake effect bound to the event loop supplied at construction.
///
/// Clones share one callback allocation. Calling wake allocates nothing and may
/// synchronously enter the event-loop proxy, so callers must release their locks.
#[derive(Clone)]
pub(crate) struct WakeHandle(Arc<dyn Fn() + Send + Sync>);

impl WakeHandle {
    pub(crate) fn new(proxy: EventLoopProxy) -> Self {
        // Own the proxy rather than consulting a process-global current runtime:
        // a delayed worker must never redirect work to a later event loop.
        Self(Arc::new(move || proxy.wake_up()))
    }

    pub(crate) fn wake(&self) {
        (self.0)();
    }

    /// Inject the wake effect while testing actual services without an event loop.
    #[cfg(test)]
    pub(crate) fn from_callback(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(wake))
    }
}
