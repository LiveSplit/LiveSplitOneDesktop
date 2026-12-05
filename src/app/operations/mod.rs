//! Executes continuations for document replacement, saving, cleaning and quit decisions.
//!
//! The pure decisions behind several of these, such as what to save before an
//! action, are state machines in the crate's `workflows` module and are tested
//! on their own. This module carries them out for the application: it opens
//! file choosers and questions, consumes their replies and applies the
//! results.

#[cfg(test)]
pub mod tests;

pub mod cleaning;
pub mod documents;
pub mod file_choices;
pub mod quit;
pub mod run;

use crate::workflows::cleaning::CleaningPrompt;
use livesplit_gui::{PendingQuit, WindowKey};
use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
    vec::IntoIter,
};

/// The operations the application has started and not yet finished.
///
/// They are independent of each other, not stages of one flow: a pending quit
/// can wait on the chooser its save opened, and a question from an editor can
/// hold back incoming documents while still letting a reset through. So each
/// keeps its own field rather than one "current operation". The fields are
/// private to this module and its children, which carry the operations out;
/// the rest of the application asks through the methods below.
#[derive(Default)]
pub struct Pending {
    // The file chooser that is open, if any, and what its answer continues.
    file_choice: Option<file_choices::FileChoiceInProgress>,
    // Only run-changing workflow questions conflict with another reset request.
    // Editor dialogs and layout-only workflows do not gate auto splitters.
    workflow_dialogs: HashSet<WindowKey>,
    // Coalesce native/menu requests while one quit confirmation is pending.
    // This observes the result only; dialog continuations own completion, so
    // dismissing the last one cancels without retaining a request cycle.
    quit: Option<PendingQuit>,
    restart: quit::RestartAfterQuit,
    // Incoming batches wait for auxiliary content to close. An active workflow
    // owns its remaining paths, so cancelling it discards only that batch.
    documents: VecDeque<IntoIter<PathBuf>>,
    // Stored only while a real question awaits its response. The prompt owns
    // its replay position and token; dropping it cancels future cleaning work.
    sum_of_best_cleaning: Option<CleaningPrompt>,
}

impl Pending {
    /// Whether a file chooser is open. It is modal to the whole application.
    pub fn chooser_open(&self) -> bool {
        self.file_choice.is_some()
    }

    /// Whether a reset conflicts with unfinished work: an open chooser or a
    /// question about the run is still waiting for the user. An undecided
    /// reset is then refused as busy at once, while the save of a reset that
    /// already happened stays pending and is tried again on a later update.
    /// Whether the reset still belongs to the current attempt is the
    /// caller's to check.
    pub fn blocks_reset(&self) -> bool {
        self.file_choice.is_some() || !self.workflow_dialogs.is_empty()
    }

    /// Forget `key` as a question about the run, once its dialog closes.
    pub fn forget_dialog(&mut self, key: WindowKey) {
        self.workflow_dialogs.remove(&key);
    }

    /// Drop the sum of best cleaning prompt, which cancels the cleaning.
    pub fn cancel_cleaning(&mut self) {
        self.sum_of_best_cleaning = None;
    }

    /// The restart request, shared with `run` so it outlives the application
    /// and is read once the event loop has returned.
    pub fn restart_observer(&self) -> quit::RestartAfterQuit {
        self.restart.clone()
    }

    // Tests outside this module inspect these directly.
    #[cfg(test)]
    pub fn workflow_dialogs(&self) -> &HashSet<WindowKey> {
        &self.workflow_dialogs
    }

    #[cfg(test)]
    pub fn sum_of_best_cleaning(&self) -> Option<&CleaningPrompt> {
        self.sum_of_best_cleaning.as_ref()
    }
}
