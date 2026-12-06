//! Shared admission and blocking execution for auto-splitter preparation jobs.
//!
//! The composition root supplies one gate to every job sharing managed files.
//! Catalog lookup, downloads, file policy and runtime adoption belong to callers.
//! A running blocking closure owns its permit even after its receiver is cancelled;
//! jobs must not capture UI-thread state or wait for callbacks into that thread.

use std::{
    error::Error,
    fmt::{self, Display, Formatter},
    sync::Arc,
};
use tokio::{
    sync::{AcquireError, Semaphore},
    task::{self, JoinError},
};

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
    ) -> Result<T, GateError> {
        let permit = self
            .0
            .clone()
            .acquire_owned()
            .await
            .map_err(GateError::Acquire)?;

        task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
        .map_err(GateError::Join)
    }
}

/// Why the gate could not return the work's own result. Failures of the work
/// itself are part of `T`; these are executor failures around it.
#[derive(Debug)]
pub enum GateError {
    /// The admission semaphore was closed. The gate never closes it, so this
    /// only reports Tokio's contract rather than an expected outcome.
    Acquire(AcquireError),
    /// The blocking job panicked or the runtime cancelled it during shutdown.
    Join(JoinError),
}

impl Display for GateError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        // Forward the executor's text unchanged. Callers record it as a
        // diagnostic, and the wrapper adds no information of its own.
        match self {
            Self::Acquire(error) => Display::fmt(error, f),
            Self::Join(error) => Display::fmt(error, f),
        }
    }
}

impl Error for GateError {
    // Display already shows the inner error, so expose its causes rather than
    // the inner error itself to avoid reporting the same text twice.
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Acquire(error) => error.source(),
            Self::Join(error) => error.source(),
        }
    }
}

#[cfg(test)]
mod tests;
