//! Owns the worker pool and its nonblocking shutdown. Content receives a
//! clonable executor and task handles while the runner owns pool lifetime.

use crate::{BackgroundExecutor, WakeHandle};
use std::io;
use tokio::runtime::{Builder, Runtime};

#[cfg(test)]
mod tests;

pub(crate) struct BackgroundRuntime(Option<Runtime>);

impl BackgroundRuntime {
    pub(crate) fn new() -> io::Result<Self> {
        // I/O needs few workers; CPU-heavy jobs belong on the blocking pool.
        Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("GUI background")
            .enable_all()
            .build()
            .map(|runtime| Self(Some(runtime)))
    }

    pub(crate) fn executor(&self, wake: WakeHandle) -> BackgroundExecutor {
        BackgroundExecutor::new(
            self.0
                .as_ref()
                .expect("runtime exists until its owner is dropped")
                .handle()
                .clone(),
            wake,
        )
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
