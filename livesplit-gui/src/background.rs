//! Owned background tasks with event-driven delivery to the UI thread.
//!
//! Futures run on the application's shared Tokio runtime. They return owned,
//! `Send` values rather than accessing widgets (which intentionally remain
//! confined to the UI thread). Keep the returned task in the owning window and
//! call `take_result` from `Application::on_background_work`. Dropping/replacing
//! that task cancels it and discards any undelivered result, so closing a window
//! cannot deliver a stale result to another window with the same key.

use std::{future::Future, sync::Arc};
use tokio::{
    runtime::{Handle, Runtime},
    sync::oneshot,
    task::{AbortHandle, JoinError},
};

pub(crate) struct BackgroundRuntime(Option<Runtime>);

impl BackgroundRuntime {
    pub(crate) fn new() -> std::io::Result<Self> {
        // I/O needs few workers; CPU-heavy jobs belong on the blocking pool.
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("GUI background")
            .enable_all()
            .build()
            .map(|runtime| Self(Some(runtime)))
    }

    pub(crate) fn executor(&self, wake: impl Fn() + Send + Sync + 'static) -> BackgroundExecutor {
        BackgroundExecutor::new(self.0.as_ref().unwrap().handle().clone(), wake)
    }
}

impl Drop for BackgroundRuntime {
    fn drop(&mut self) {
        // This also covers failures while setting up the runner. Neither normal
        // exit nor an early error should wait on non-interruptible blocking jobs.
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

#[derive(Clone)]
pub struct BackgroundExecutor {
    handle: Handle,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl BackgroundExecutor {
    pub(crate) fn new(handle: Handle, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            handle,
            wake: Arc::new(wake),
        }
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
                wake();
            }
        });
        BackgroundTask { receiver, abort }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn completion_is_published_before_the_ui_wakes() {
        let runtime = BackgroundRuntime::new().unwrap();
        let (wake, wakes) = mpsc::channel();
        let executor = runtime.executor(move || {
            let _ = wake.send(());
        });
        let (finish, finished) = oneshot::channel();
        let mut task = executor.spawn(async move {
            finished.await.unwrap();
            42
        });
        assert!(task.take_result().is_none());
        finish.send(()).unwrap();
        wakes.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(task.take_result().unwrap().unwrap(), 42);
        assert!(task.take_result().is_none());
    }

    #[test]
    fn dropping_a_task_cancels_its_future_without_delivery() {
        struct SignalDrop(mpsc::Sender<()>);
        impl Drop for SignalDrop {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let runtime = BackgroundRuntime::new().unwrap();
        let (wake, wakes) = mpsc::channel();
        let executor = runtime.executor(move || {
            let _ = wake.send(());
        });
        let (dropped, drops) = mpsc::channel();
        let (started, starts) = mpsc::channel();
        let task = executor.spawn(async move {
            let _guard = SignalDrop(dropped);
            started.send(()).unwrap();
            std::future::pending::<()>().await;
        });
        starts.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(task);
        drops.recv_timeout(Duration::from_secs(5)).unwrap();
        // A fresh job proves the executor still processes completions after
        // cancellation. Only this job should cause a UI wake.
        let mut next = executor.spawn(async { 7 });
        wakes.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(next.take_result().unwrap().unwrap(), 7);
        assert!(wakes.try_recv().is_err());
    }

    #[test]
    fn a_panicking_job_reports_failure_instead_of_leaving_loading_stuck() {
        let runtime = BackgroundRuntime::new().unwrap();
        let (wake, wakes) = mpsc::channel();
        let executor = runtime.executor(move || {
            let _ = wake.send(());
        });
        let mut task = executor.spawn(async { panic!("test worker panic") });
        wakes.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(task.take_result().unwrap().unwrap_err().is_panic());
    }
}
