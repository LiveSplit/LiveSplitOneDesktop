//! Owned background tasks with event-driven delivery to the UI thread.
//!
//! Futures run on the application's shared Tokio runtime. They return owned,
//! `Send` values rather than accessing widgets (which intentionally remain
//! confined to the UI thread). Keep the returned task in the owning window and
//! call `take_result` from `Application::on_background_work`. Dropping/replacing
//! that task cancels it and discards any undelivered result, so closing a window
//! cannot deliver a stale result to another window with the same key.

use crate::host::wake::WakeHandle;
use std::future::Future;
#[cfg(any(test, feature = "test-support"))]
use std::io;
#[cfg(any(test, feature = "test-support"))]
use tokio::runtime::{Builder, Runtime};
use tokio::{
    runtime::Handle,
    sync::oneshot,
    task::{AbortHandle, JoinError},
};

#[derive(Clone)]
pub struct BackgroundExecutor {
    handle: Handle,
    wake: WakeHandle,
}

impl BackgroundExecutor {
    pub(crate) fn new(handle: Handle, wake: WakeHandle) -> Self {
        Self { handle, wake }
    }

    /// Spawn asynchronous work. Panics are delivered as `JoinError`, allowing
    /// the UI to leave its loading state instead of waiting forever.
    pub fn spawn<T: Send + 'static>(
        &self,
        future: impl Future<Output = T> + Send + 'static,
    ) -> BackgroundTask<T> {
        let worker = self.handle.spawn(future);
        let abort = worker.abort_handle();
        let (sender, receiver) = oneshot::channel();
        let wake = self.wake.clone();
        self.handle.spawn(async move {
            // Publish before waking: even an otherwise idle event loop can
            // consume the result immediately, without polling or a lost wake.
            if sender.send(worker.await).is_ok() {
                wake.wake();
            }
        });
        BackgroundTask { receiver, abort }
    }
}

/// Test support: the runtime behind an executor from
/// [`BackgroundExecutor::idle_for_tests`]. Dropping it cancels the work.
///
/// Compiled for this crate's tests and for dependents that enable the
/// `test-support` feature in their dev-dependencies, so it never reaches a
/// release build.
#[cfg(any(test, feature = "test-support"))]
pub struct IdleRuntime {
    // Held only so its tasks live, unpolled, until it is dropped.
    _runtime: Runtime,
}

#[cfg(any(test, feature = "test-support"))]
impl BackgroundExecutor {
    /// Use the caller's runtime to drive real tasks in a windowless test.
    /// Completion does not post native events. The test owns the runtime and
    /// can observe progress through its tasks' own synchronization.
    pub fn for_test_runtime(handle: &Handle) -> Self {
        Self::new(handle.clone(), WakeHandle::from_callback(|| {}))
    }

    /// Test support: an executor that accepts work but never runs it.
    ///
    /// Tests use it to check that an action starts background work (its task
    /// shows as loading) without performing the work, which may need the
    /// network. Its runtime has a single thread that nothing ever drives, so
    /// spawned futures are never polled; they are dropped with the returned
    /// runtime, which must outlive the executor's tasks.
    pub fn idle_for_tests() -> io::Result<(Self, IdleRuntime)> {
        let runtime = Builder::new_current_thread().build()?;
        let executor = Self::for_test_runtime(runtime.handle());
        Ok((executor, IdleRuntime { _runtime: runtime }))
    }
}

pub struct BackgroundTask<T> {
    receiver: oneshot::Receiver<Result<T, JoinError>>,
    abort: AbortHandle,
}

impl<T> BackgroundTask<T> {
    /// Never waits. A result is returned exactly once; the owner should then
    /// remove this task from its state, including on failure.
    pub fn take_result(&mut self) -> Option<Result<T, JoinError>> {
        self.receiver.try_recv().ok()
    }
}

impl<T> Drop for BackgroundTask<T> {
    fn drop(&mut self) {
        self.receiver.close();
        self.abort.abort();
        // Tokio cannot interrupt a running `spawn_blocking` closure. Such work
        // must operate on private state and return a value to be adopted by the
        // UI, never mutate the live application after cancellation.
    }
}
