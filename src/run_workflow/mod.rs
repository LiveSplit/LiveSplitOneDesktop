//! Pure save-before-reset/open/close sequencing and owned question responses.
//!
//! This module owns stages and decisions, not dialogs, persistence, timer mutation
//! or completion handles. The caller consumes each step once, supplies fresh dirty
//! state at inspection boundaries and reports save success before continuing.
//! A reset step always proceeds to its final action, even if the timer rejects it.

use crate::document::AttemptTimes;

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

/// Caller-observed state at an inspection boundary. Do not retain this snapshot
/// across a question or save: either can allow the underlying files to change.
#[derive(Clone, Copy, Default)]
pub struct MainWindowDialogState {
    pub current_attempt_has_new_best_times: bool,
    pub splits_modified: bool,
    pub layout_modified: bool,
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

/// The update-times choice is resolved before any save/reset work can be issued.
#[derive(Clone)]
pub struct ConfirmedWorkflow {
    workflow: MainWindowWorkflow,
    update_times: bool,
}

#[derive(Clone)]
pub enum WorkflowQuestion {
    UpdateTimes(MainWindowWorkflow),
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
    Splits(AttemptTimes),
    Layout,
}

/// Completion selects the next inspection, so a splits save cannot bypass the
/// fresh layout check and a layout save cannot repeat a previous confirmation.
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
    workflow: ConfirmedWorkflow,
}

impl MainWindowWorkflow {
    /// An explicit update-times choice bypasses its question. Without one, only
    /// a reset-capable action with new best times asks; other resets include times.
    pub fn begin(self, update_times: Option<bool>, state: MainWindowDialogState) -> WorkflowStep {
        if self.requires_reset()
            && state.current_attempt_has_new_best_times
            && update_times.is_none()
        {
            WorkflowStep::Question(WorkflowQuestion::UpdateTimes(self))
        } else {
            WorkflowStep::CheckSplits(ConfirmedWorkflow {
                workflow: self,
                update_times: update_times.unwrap_or(true),
            })
        }
    }

    fn requires_reset(self) -> bool {
        matches!(
            self,
            Self::Reset | Self::NewSplits | Self::OpenSplits | Self::Exit
        )
    }
}

impl ConfirmedWorkflow {
    pub fn check_splits(self, state: MainWindowDialogState) -> WorkflowStep {
        if state.splits_modified
            && matches!(
                self.workflow,
                MainWindowWorkflow::NewSplits
                    | MainWindowWorkflow::OpenSplits
                    | MainWindowWorkflow::Exit
            )
        {
            WorkflowStep::Question(WorkflowQuestion::SaveSplits(self))
        } else {
            WorkflowStep::CheckLayout(self)
        }
    }

    pub fn check_layout(
        self,
        state: MainWindowDialogState,
        replaces_linked_layout: bool,
    ) -> WorkflowStep {
        let replaces_layout = match self.workflow {
            MainWindowWorkflow::OpenSplits => replaces_linked_layout,
            MainWindowWorkflow::NewLayout
            | MainWindowWorkflow::OpenLayout
            | MainWindowWorkflow::Exit => true,
            MainWindowWorkflow::Reset | MainWindowWorkflow::NewSplits => false,
        };
        if state.layout_modified && replaces_layout {
            WorkflowStep::Question(WorkflowQuestion::SaveLayout(self))
        } else {
            self.ready()
        }
    }

    fn ready(self) -> WorkflowStep {
        if self.workflow.requires_reset() {
            WorkflowStep::Reset(WorkflowReset { workflow: self })
        } else {
            WorkflowStep::Finish(self.workflow)
        }
    }
}

impl WorkflowQuestion {
    /// An independent reset would invalidate pending decisions about this run's
    /// best times or saved contents. Layout-only workflows do not need that
    /// protection and must not prevent an auto splitter from resetting the run.
    pub fn conflicts_with_reset(&self) -> bool {
        match self {
            Self::UpdateTimes(workflow) => workflow.requires_reset(),
            Self::SaveSplits(workflow) | Self::SaveLayout(workflow) => {
                workflow.workflow.requires_reset()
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
            Self::UpdateTimes(workflow) => WorkflowStep::CheckSplits(ConfirmedWorkflow {
                workflow,
                update_times: requested,
            }),
            Self::SaveSplits(workflow) => WorkflowStep::Save(WorkflowSave {
                target: SaveTarget::Splits(if workflow.update_times {
                    AttemptTimes::Include
                } else {
                    AttemptTimes::Discard
                }),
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
    pub fn target(&self) -> SaveTarget {
        self.target
    }

    pub fn requested(&self) -> bool {
        self.requested
    }

    /// A newer split, or even a new personal best, may have arrived during
    /// the write. Re-evaluate the questions before resetting or replacing it.
    pub fn reconsider(self, state: MainWindowDialogState) -> WorkflowStep {
        self.workflow.workflow.begin(None, state)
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
    pub fn update_times(&self) -> bool {
        self.workflow.update_times
    }

    pub fn save_on_reset_applies(&self) -> bool {
        self.workflow.workflow == MainWindowWorkflow::Reset
    }

    /// The reset result belongs to its completion handle, not to a final-action
    /// guard. Keeping only the final action makes repeating this reset impossible.
    pub fn complete(self) -> WorkflowStep {
        WorkflowStep::Finish(self.workflow.workflow)
    }
}
