//! Owns gated runtime preparation and adoption. The caller resolves the
//! selected path and settings before activation and reports catalogue errors.

use crate::timer::commands::{MainWindowCommandBlocker, MainWindowCommandSink};
use livesplit_core::{StoredAutoSplitterSettings, auto_splitting::Runtime};
use std::{error::Error, path::PathBuf, sync::Arc};

/// Candidate runtimes cannot issue timer commands before the UI adopts them.
/// Cancelling a job discards this value; non-interruptible compilation can then
/// finish harmlessly on the blocking worker.
pub struct PreparedAutoSplitter {
    runtime: Runtime<MainWindowCommandSink>,
    activation: MainWindowCommandBlocker,
}

impl PreparedAutoSplitter {
    /// Load a candidate behind its own gate. Every command stays blocked
    /// until the owner explicitly adopts this particular runtime.
    pub fn load(
        path: PathBuf,
        sink: MainWindowCommandSink,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let (sink, activation) = sink.deferred();
        // An update may consume a game event only once. Keep the worker
        // suspended while the background result is waiting for the UI.
        let runtime = Runtime::new_suspended();
        runtime.load_from_path(sink, path)?;
        Ok(Self {
            runtime,
            activation,
        })
    }

    pub fn restore_settings(&self, settings: &StoredAutoSplitterSettings) {
        // The selected run/settings snapshot is captured when the job starts.
        // A module update can change its cache path, so Core's path-based restore
        // alone is insufficient. Publish the explicit map before command
        // admission is enabled; no candidate can drive the timer while loading.
        self.runtime
            .set_settings_map(settings.settings_map().clone());
    }

    /// Inspect or configure the candidate while its timer commands are gated.
    pub fn runtime(&self) -> &Runtime<MainWindowCommandSink> {
        &self.runtime
    }

    /// Let an editor discover the module's settings widgets. Preview updates
    /// may change private module state, but cannot issue live timer commands.
    pub fn start_preview(&mut self) {
        self.runtime.start_updates();
    }

    pub fn activate(mut self) -> Arc<Runtime<MainWindowCommandSink>> {
        self.activation.set_blocked(false);
        // The first update may immediately start the timer. An existing
        // editor preview keeps its state when its run is accepted.
        self.runtime.start_updates();
        Arc::new(self.runtime)
    }
}
