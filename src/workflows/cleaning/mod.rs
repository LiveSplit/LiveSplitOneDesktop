//! Pure asynchronous cleaning stages, run snapshots and decision replay.
//!
//! The core cleaner borrows its run; an owned prompt retains its cleanup token and
//! replay cursor between responses. Window storage, dialog construction and editor
//! effects stay in the application. Callers consume each effect once and apply an
//! accepted token before advancing its cursor, using the same editor session whose
//! normalized run supplied the initial snapshot. Language is supplied per replay.

use livesplit_core::{
    Lang, Run,
    run::editor::cleaning::{CleanUp as SumOfBestCleanUp, SumOfBestCleaner},
};

#[cfg(test)]
mod tests;

/// A response to the current candidate; cancelling keeps earlier accepted edits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SumOfBestCleaningDecision {
    Apply,
    Skip,
    Cancel,
}

/// Effects and outcomes are explicit: an empty initial search may show an info
/// message, while finishing after any decision or cancelling must remain silent.
pub enum CleaningStep {
    Continue(CleaningReplay),
    Prompt(CleaningPrompt),
    Apply {
        clean_up: SumOfBestCleanUp,
        next: CleaningReplay,
    },
    Empty,
    Finished,
}

/// Only a real pending question can receive a decision, so a token cannot be
/// absent or refer to a different replay position. It owns no editor borrow.
pub struct CleaningPrompt {
    replay: CleaningReplay,
    description: String,
    clean_up: SumOfBestCleanUp,
}

/// Cursor for candidate selection, independent of the live editor. A recorded
/// Apply assumes its emitted token was applied before this cursor is resumed.
pub struct CleaningReplay {
    initial_run: Run,
    decisions: Vec<RecordedDecision>,
}

enum RecordedDecision {
    Apply,
    Skip,
}

impl CleaningStep {
    /// Capture the normalized editor run once. Replays clone this fixed snapshot;
    /// their work and allocation are bounded by the run/history and
    /// occur only on explicit cleaning requests or responses, never while drawing.
    pub fn start(run: &Run) -> Self {
        Self::Continue(CleaningReplay {
            initial_run: run.clone(),
            decisions: Vec::new(),
        })
    }
}

impl CleaningPrompt {
    pub fn description(&self) -> &str {
        &self.description
    }

    /// Reopening without answering preserves the cursor and regenerates the same
    /// candidate's description using the caller's current language.
    pub fn repeat(self) -> CleaningStep {
        CleaningStep::Continue(self.replay)
    }

    pub fn respond(self, decision: SumOfBestCleaningDecision) -> CleaningStep {
        let Self {
            mut replay,
            clean_up,
            ..
        } = self;

        match decision {
            SumOfBestCleaningDecision::Apply => {
                replay.decisions.push(RecordedDecision::Apply);
                CleaningStep::Apply {
                    clean_up,
                    next: replay,
                }
            }
            SumOfBestCleaningDecision::Skip => {
                replay.decisions.push(RecordedDecision::Skip);
                CleaningStep::Continue(replay)
            }
            SumOfBestCleaningDecision::Cancel => CleaningStep::Finished,
        }
    }
}

impl CleaningReplay {
    pub fn next(self, lang: Lang) -> CleaningStep {
        match self.next_potential(lang) {
            Some((description, clean_up)) => CleaningStep::Prompt(CleaningPrompt {
                replay: self,
                description,
                clean_up,
            }),
            None if self.decisions.is_empty() => CleaningStep::Empty,
            None => CleaningStep::Finished,
        }
    }

    fn next_potential(&self, lang: Lang) -> Option<(String, SumOfBestCleanUp)> {
        // The public cleaner borrows its run and its tokens have no equality
        // implementation. Replay decisions against a frozen snapshot to resume
        // across asynchronous dialogs without self-references or comparing
        // localized descriptions. Replaying accepted removals also preserves
        // the cleaner's traversal when a removal affects later predictions.
        // This work happens only on dialog responses, never on frame updates.
        let mut replay = self.initial_run.clone();
        let mut cleaner = SumOfBestCleaner::new(&mut replay, lang);

        for decision in &self.decisions {
            let potential = cleaner.next_potential_clean_up()?;

            if matches!(decision, RecordedDecision::Apply) {
                let clean_up = potential.into();
                cleaner.apply(clean_up);
            }
        }

        let potential = cleaner.next_potential_clean_up()?;
        Some((potential.to_string(), potential.into()))
    }
}
