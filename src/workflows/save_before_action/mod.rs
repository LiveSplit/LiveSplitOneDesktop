//! Pure save-before-reset/open/close sequencing and owned question responses.
//!
//! This module owns stages and decisions, not dialogs, persistence, timer mutation
//! or completion handles. The caller consumes each step once, supplies fresh dirty
//! state at inspection boundaries and reports save success before continuing.
//! A reset attempted against the confirmed revision proceeds to its final action
//! even if the timer was idle. A superseded decision returns to confirmation.

use crate::{
    layout::shared::LayoutRevision,
    storage::documents::{AttemptTimes, AutoSplitterData},
    timer::commands::AttemptRevision,
};
use livesplit_core::Run;
use std::rc::Rc;

#[cfg(test)]
mod tests;

/// Requested operation whose required confirmations precede any reset or final
/// action. It identifies policy only; the application executes the operation.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MainWindowWorkflow {
    Reset,
    NewSplits,
    OpenSplits,
    NewLayout,
    OpenLayout,
    Exit,
}

/// Caller-observed state at an inspection boundary. Dirty flags are read
/// again at each inspection. Revisions identify previously reviewed content.
#[derive(Clone, Copy, Default)]
pub struct MainWindowDialogState {
    pub attempt: AttemptRevision,
    pub current_attempt_has_new_best_times: bool,
    pub splits_modified: bool,
    pub modified_layout: Option<LayoutRevision>,
}

/// An owned continuation; only question responses need to be cloned for buttons.
/// Inspection steps deliberately carry no dirty-state snapshot across an effect.
#[derive(Clone)]
pub enum WorkflowStep {
    CheckSplits(ConfirmedWorkflow),
    CheckLayout(ConfirmedWorkflow),
    Question(WorkflowQuestion),
    Save(WorkflowSave),
    Reset(WorkflowReset),
    Finish(MainWindowWorkflow),
    CancelReset,
    Stop,
}

/// The run revision inspected before asking for a timing decision. Restarting
/// also carries the obligation to offer newer splits before replacing them.
#[derive(Clone, Copy)]
pub struct PendingWorkflow {
    action: MainWindowWorkflow,
    attempt: AttemptRevision,
    // A fresh timing change can affect the saved attempt without setting
    // core's run dirty bit, for example a pause after saving active splits.
    splits_changed: bool,
}

/// Only a resolved timing decision can issue a splits save or a reset.
#[derive(Clone)]
pub struct ConfirmedWorkflow {
    pending: PendingWorkflow,
    update_times: bool,
    documents: DocumentDecisions,
}

#[derive(Clone, Default)]
struct DocumentDecisions {
    // Alternative buttons share the same observation. Reset and layout-only
    // actions keep the run, so neither needs a copy of its persistent fields.
    data: Option<Rc<AutoSplitterData>>,
    // A renewed splits decision must not ask about an identical layout twice.
    reviewed_layout: Option<LayoutRevision>,
}

#[derive(Clone)]
pub enum WorkflowQuestion {
    UpdateTimes(PendingWorkflow),
    SaveSplits(ConfirmedWorkflow),
    SaveLayout(ConfirmedWorkflow),
}

#[derive(Clone, Copy)]
pub enum WorkflowAnswer {
    Yes,
    No,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveTarget {
    Splits(SplitsSave),
    Layout,
}

/// A manual save uses the current attempt. A workflow's answer applies only
/// to the attempt progress it inspected, including across a path chooser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitsSave {
    Current,
    Confirmed(AttemptTimes, AttemptRevision),
}

impl SplitsSave {
    /// Resolve the timing choice under the lock used to copy the save inputs.
    pub fn times(self, current: AttemptRevision) -> Option<AttemptTimes> {
        match self {
            Self::Current => Some(AttemptTimes::Include),
            Self::Confirmed(times, expected) => (current == expected).then_some(times),
        }
    }
}

/// Completion selects the next inspection. A successful splits save still
/// checks the layout, and a stale attempt returns to timing confirmation.
#[derive(Clone)]
pub struct WorkflowSave {
    target: SaveTarget,
    requested: bool,
    workflow: ConfirmedWorkflow,
}

/// A reset effect issued only after required confirmations and saves finish.
/// Its caller owns timer mutation, optional saving and completion delivery.
#[derive(Clone)]
pub struct WorkflowReset {
    action: MainWindowWorkflow,
    update_times: bool,
    // Explicit reset commands supply their own timing policy and do not wait
    // on any user decision. Interactive resets are tied to the inspected times.
    attempt: Option<AttemptRevision>,
    documents: DocumentDecisions,
}

impl MainWindowWorkflow {
    /// An explicit update-times choice bypasses its question. Without one, only
    /// a reset-capable action with new best times asks; other resets include times.
    pub fn begin(self, update_times: Option<bool>, state: MainWindowDialogState) -> WorkflowStep {
        if self == Self::Reset
            && let Some(update_times) = update_times
        {
            return WorkflowStep::Reset(WorkflowReset {
                action: self,
                update_times,
                attempt: None,
                documents: DocumentDecisions::default(),
            });
        }

        PendingWorkflow {
            action: self,
            attempt: state.attempt,
            splits_changed: false,
        }
        .begin(update_times, state)
    }

    fn reconsider(self, state: MainWindowDialogState) -> WorkflowStep {
        PendingWorkflow {
            action: self,
            attempt: state.attempt,
            splits_changed: true,
        }
        .begin(None, state)
    }

    fn requires_reset(self) -> bool {
        matches!(
            self,
            Self::Reset | Self::NewSplits | Self::OpenSplits | Self::Exit
        )
    }

    fn replaces_splits(self) -> bool {
        matches!(self, Self::NewSplits | Self::OpenSplits | Self::Exit)
    }
}

impl PendingWorkflow {
    fn begin(self, choice: Option<bool>, state: MainWindowDialogState) -> WorkflowStep {
        if self.action.requires_reset()
            && state.current_attempt_has_new_best_times
            && choice.is_none()
        {
            WorkflowStep::Question(WorkflowQuestion::UpdateTimes(self))
        } else {
            self.confirm(choice.unwrap_or(true))
        }
    }

    fn confirm(self, update_times: bool) -> WorkflowStep {
        WorkflowStep::CheckSplits(ConfirmedWorkflow {
            pending: self,
            update_times,
            documents: DocumentDecisions::default(),
        })
    }

    fn attempt_changed(self, state: MainWindowDialogState) -> bool {
        self.action.requires_reset() && self.attempt != state.attempt
    }
}

impl ConfirmedWorkflow {
    pub fn replaces_splits(&self) -> bool {
        self.pending.action.replaces_splits()
    }

    pub fn check_splits(mut self, state: MainWindowDialogState, run: Option<&Run>) -> WorkflowStep {
        if self.pending.attempt_changed(state) {
            return self.pending.action.reconsider(state);
        }

        if self.replaces_splits() {
            if state.splits_modified || self.pending.splits_changed {
                // Yes will acknowledge what is actually written. No discards
                // values through the answer and needs a new observation only
                // if the workflow then waits for a layout decision.
                self.documents.data = None;
                return WorkflowStep::Question(WorkflowQuestion::SaveSplits(self));
            }
            self.documents.data = run.map(|run| Rc::new(AutoSplitterData::capture(run)));
        }
        WorkflowStep::CheckLayout(self)
    }

    pub fn check_layout(
        mut self,
        state: MainWindowDialogState,
        replaces_linked_layout: bool,
        run: Option<&Run>,
    ) -> WorkflowStep {
        if self.pending.attempt_changed(state) {
            return self.pending.action.reconsider(state);
        }

        let replaces_layout = match self.pending.action {
            MainWindowWorkflow::OpenSplits => replaces_linked_layout,
            MainWindowWorkflow::NewLayout
            | MainWindowWorkflow::OpenLayout
            | MainWindowWorkflow::Exit => true,
            MainWindowWorkflow::Reset | MainWindowWorkflow::NewSplits => false,
        };
        if let Some(revision) = state.modified_layout
            && replaces_layout
            && self.documents.reviewed_layout != Some(revision)
        {
            self.documents.reviewed_layout = Some(revision);
            if self.needs_splits_observation() {
                self.documents.data = run.map(|run| Rc::new(AutoSplitterData::capture(run)));
            }
            WorkflowStep::Question(WorkflowQuestion::SaveLayout(self))
        } else {
            self.ready()
        }
    }

    pub fn needs_splits_observation(&self) -> bool {
        self.replaces_splits() && self.documents.data.is_none()
    }

    fn ready(self) -> WorkflowStep {
        if self.pending.action.requires_reset() {
            WorkflowStep::Reset(WorkflowReset {
                action: self.pending.action,
                attempt: Some(self.pending.attempt),
                update_times: self.update_times,
                documents: self.documents,
            })
        } else {
            WorkflowStep::Finish(self.pending.action)
        }
    }
}

impl WorkflowQuestion {
    /// An independent reset would invalidate pending decisions about this run's
    /// best times or saved contents. Layout-only workflows do not need that
    /// protection and must not prevent an auto splitter from resetting the run.
    pub fn conflicts_with_reset(&self) -> bool {
        match self {
            Self::UpdateTimes(pending) => pending.action.requires_reset(),
            Self::SaveSplits(workflow) | Self::SaveLayout(workflow) => {
                workflow.pending.action.requires_reset()
            }
        }
    }

    pub fn answer(self, answer: WorkflowAnswer) -> WorkflowStep {
        let requested = match answer {
            WorkflowAnswer::Yes => true,
            WorkflowAnswer::No => false,
            WorkflowAnswer::Cancel => {
                // Cancelling Update Times answers the reset request directly.
                // Cancelling a save stops the enclosing document workflow.
                return match self {
                    Self::UpdateTimes(_) => WorkflowStep::CancelReset,
                    Self::SaveSplits(_) | Self::SaveLayout(_) => WorkflowStep::Stop,
                };
            }
        };

        match self {
            Self::UpdateTimes(pending) => pending.confirm(requested),
            Self::SaveSplits(workflow) => WorkflowStep::Save(WorkflowSave {
                target: SaveTarget::Splits(SplitsSave::Confirmed(
                    if workflow.update_times {
                        AttemptTimes::Include
                    } else {
                        AttemptTimes::Discard
                    },
                    workflow.pending.attempt,
                )),
                requested,
                workflow,
            }),
            Self::SaveLayout(workflow) => WorkflowStep::Save(WorkflowSave {
                target: SaveTarget::Layout,
                requested,
                workflow,
            }),
        }
    }
}

impl WorkflowSave {
    /// A successful write acknowledges its captured data, including settings
    /// synchronized just before serialization. An edit during the write
    /// requires another splits decision. Only a new attempt revision also
    /// invalidates the runner's earlier update-times answer.
    pub fn after_splits_save(
        mut self,
        data: Rc<AutoSplitterData>,
        newer_splits: bool,
    ) -> WorkflowStep {
        if newer_splits {
            self.workflow.pending.splits_changed = true;
            return WorkflowStep::CheckSplits(self.workflow);
        }

        self.workflow.documents.data = Some(data);
        WorkflowStep::CheckLayout(self.workflow)
    }

    pub fn target(&self) -> SaveTarget {
        self.target
    }

    pub fn requested(&self) -> bool {
        self.requested
    }

    /// A newer split, or even a new personal best, may have arrived during
    /// the write. Re-evaluate the questions before resetting or replacing it.
    pub fn reconsider(self, state: MainWindowDialogState) -> WorkflowStep {
        self.workflow.pending.action.reconsider(state)
    }

    /// A layout Save As changed the outgoing run after its save decision.
    /// Recheck the splits before any run replacement, preserving the
    /// runner's update-times choice for that same attempt.
    pub fn after_layout_relink(self) -> WorkflowStep {
        WorkflowStep::CheckSplits(self.workflow)
    }

    /// None stops the workflow after a failed/cancelled requested save. A skipped
    /// save needs no result. Some also authorizes the established redraw request.
    pub fn complete(self, succeeded: bool) -> Option<WorkflowStep> {
        if self.requested && !succeeded {
            return None;
        }

        Some(match self.target {
            SaveTarget::Splits(_) => WorkflowStep::CheckLayout(self.workflow),
            SaveTarget::Layout => self.workflow.ready(),
        })
    }
}

impl WorkflowReset {
    pub fn checks_auto_splitter_data(&self) -> bool {
        self.documents.data.is_some()
    }

    /// Check under the timer write lock immediately before applying the reset.
    pub fn accepts(&self, attempt: AttemptRevision, run: &Run) -> bool {
        self.attempt.is_none_or(|expected| expected == attempt)
            && self
                .documents
                .data
                .as_ref()
                .is_none_or(|data| data.matches(run))
    }

    /// Reopen the splits decision for changed stored data. Only a change to
    /// the attempt itself needs another update-times decision.
    pub fn reconsider(self, state: MainWindowDialogState) -> WorkflowStep {
        if self.attempt == Some(state.attempt) {
            return WorkflowStep::CheckSplits(ConfirmedWorkflow {
                pending: PendingWorkflow {
                    action: self.action,
                    attempt: state.attempt,
                    splits_changed: true,
                },
                update_times: self.update_times,
                documents: self.documents,
            });
        }
        self.action.reconsider(state)
    }

    pub fn update_times(&self) -> bool {
        self.update_times
    }

    pub fn save_on_reset_applies(&self) -> bool {
        self.action == MainWindowWorkflow::Reset
    }

    /// The reset result belongs to its completion handle, not to a final-action
    /// guard. Keeping only the final action makes repeating this reset impossible.
    pub fn complete(self) -> WorkflowStep {
        WorkflowStep::Finish(self.action)
    }
}
