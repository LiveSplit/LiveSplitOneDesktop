//! Shared admission and blocking execution for auto-splitter preparation jobs.
//!
//! The composition root supplies one gate to every job sharing managed files.
//! Catalog lookup, downloads, file policy and runtime adoption belong to callers.
//! A running blocking closure owns its permit even after its receiver is cancelled;
//! jobs must not capture UI-thread state or wait for callbacks into that thread.

use crate::integrations::auto_splitter_catalog::Error;
use std::sync::Arc;
use tokio::{sync::Semaphore, task};

// One replacement/compilation/rollback transaction at a time protects managed
// files and bounds compiler memory use, including abandoned blocking jobs.
const CONCURRENT_PREPARATIONS: usize = 1;

/// Explicitly shared preparation admission; clone for jobs and editor instances.
/// Create once for a shared managed directory, never independently per window.
#[derive(Clone)]
pub struct PreparationGate(Arc<Semaphore>);

impl PreparationGate {
    /// Create an admission domain. Callers must reuse its clones for jobs that
    /// share managed files, including jobs retained after a window closes.
    pub fn new() -> Self {
        Self(Arc::new(Semaphore::new(CONCURRENT_PREPARATIONS)))
    }

    /// Run owned work under the gate, retaining admission through closure return
    /// or unwind. Cancelling this future only cancels waiting/receiving; it cannot
    /// interrupt an already running closure or release that closure's permit.
    pub async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, Error> {
        let permit = self.0.clone().acquire_owned().await?;
        task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
        .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests;
