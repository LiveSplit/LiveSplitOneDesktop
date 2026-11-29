//! Retains a completed attempt for Save on Reset until the UI can write it.
//! Producers capture under the timer lock. The UI invalidates the document
//! under the same lock on replacement and always performs I/O unlocked.

use livesplit_core::Timer;
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};

/// Identifies the splits document that opened a reset's Save As chooser.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct ResetSaveDocument(u64);

#[derive(Default)]
struct Pending {
    document: ResetSaveDocument,
    revision: u64,
    timer: Option<Timer>,
}

/// Producers only take a snapshot when Save on Reset is enabled. The UI
/// thread consumes it or invalidates it when replacing the splits document.
#[derive(Default)]
pub struct ResetSaves {
    enabled: AtomicBool,
    ready: AtomicBool,
    pending: Mutex<Pending>,
}

impl ResetSaves {
    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending
            .lock()
            .expect("reset save lock should not be poisoned")
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    /// The latest reset includes all previously recorded attempts. Keep at
    /// most one snapshot while a file chooser is open. Unsuccessful resets
    /// never reach here, and the default disabled policy never clones a timer.
    pub fn record(&self, timer: &Timer) {
        if self.enabled.load(Ordering::Relaxed) {
            let mut pending = self.pending();
            pending.revision += 1;
            pending.timer = Some(timer.clone());
            self.ready.store(true, Ordering::Release);
        }
    }

    pub fn document(&self) -> Option<ResetSaveDocument> {
        self.ready
            .load(Ordering::Acquire)
            .then(|| self.pending().document)
    }

    /// Sample under the timer lock when capturing a manual save. After it
    /// succeeds the UI may discard this particular autosave, since the file
    /// already contains its attempt. A reset racing the write must still save.
    pub fn revision(&self) -> Option<u64> {
        self.ready
            .load(Ordering::Acquire)
            .then(|| self.pending().revision)
    }

    pub fn acknowledge(&self, revision: u64) {
        let mut pending = self.pending();
        if pending.revision == revision {
            pending.timer = None;
            self.ready.store(false, Ordering::Relaxed);
        }
    }

    pub fn replace_document(&self) {
        let mut pending = self.pending();
        pending.document.0 += 1;
        pending.timer = None;
        self.ready.store(false, Ordering::Relaxed);
    }

    /// A chooser answer for an older document must leave the new one alone.
    pub fn take(&self, document: ResetSaveDocument) -> Option<Timer> {
        let mut pending = self.pending();
        if pending.document != document {
            return None;
        }
        self.ready.store(false, Ordering::Relaxed);
        pending.timer.take()
    }
}
