//! Applies pure run-workflow steps to application-owned dialogs, files and timer.
//!
//! Sequencing and decisions belong to `run_workflow`; this adapter owns localized
//! questions, dirty-state observations, redraw publication and reset completion.
//! UI-thread callers release content borrows before delivering errors or opening
//! dialogs, and consume each owned effect before advancing to the next step.

use crate::{
    app::{
        LiveSplitOne,
        workflows::file_choices::{FileFollowUp, FilePurpose},
    },
    localization,
    storage::{
        config::Config,
        documents::{Kind, OpenRequest, Prepared},
    },
    timer::commands::ResetRequestCompletion,
    ui::{
        commands::{DialogContinuation, MainWindowWorkflowResponse, WorkflowCompletion},
        windows::{
            DialogButtonConfig, DialogButtonLabel, FileStep, MAIN_WINDOW_KEY, MainWindow,
            MainWindowAction, MainWindowDialogState, MainWindowFile, MainWindowWorkflow,
            QuestionDialogConfig,
        },
    },
    workflows::save_before_action::{
        SaveTarget, WorkflowAnswer, WorkflowQuestion, WorkflowReset, WorkflowSave, WorkflowStep,
    },
};
use livesplit_core::event;
use livesplit_gui::{QuitCompletion, QuitDecision, QuitReason, WindowKey};
use std::{path::PathBuf, vec::IntoIter};

impl LiveSplitOne {
    fn main_window_dialog_state(&self) -> MainWindowDialogState {
        self.main_window
            .as_ref()
            .map(MainWindow::main_window_dialog_state)
            .unwrap_or_default()
    }

    /// Perform `action`, showing a chooser if it needs a path, with nothing
    /// waiting for its answer. Returns whether it finished and succeeded now.
    pub fn perform_main_window_action(&mut self, action: MainWindowAction) -> bool {
        let step = self.main_window_file_step(action);
        // End the content borrow before constructing a modal owned by that same
        // window. A failed save stops its workflow only after publishing its error.
        self.continue_main_window_file(step, FileFollowUp::Nothing)
    }

    fn main_window_file_step(&mut self, action: MainWindowAction) -> FileStep {
        self.main_window
            .as_mut()
            .map(|window| window.perform_main_window_action(action))
            .unwrap_or(FileStep::Finished(Ok(false.into())))
    }

    fn complete_reset_request(&self, completion: &WorkflowCompletion, result: event::Result) {
        if let WorkflowCompletion::Reset(completion) = completion {
            completion.complete(result);
        }
    }

    fn perform_main_window_reset(
        &mut self,
        reset: WorkflowReset,
        completion: &WorkflowCompletion,
    ) -> WorkflowStep {
        let save_splits = reset.save_on_reset_applies() && self.config.read(Config::save_on_reset);
        let (result, saved) = if let Some(window) = self.main_window.as_mut() {
            let Some(outcome) = window.perform_reset_action(&reset, save_splits) else {
                return reset.reconsider(window.main_window_dialog_state());
            };
            outcome
        } else {
            (
                Err(event::Error::Unsupported),
                FileStep::Finished(Ok(false.into())),
            )
        };
        // Saving follows the timer mutation. Report persistence errors now, but
        // keep the actual reset event as the queued caller's completion result.
        // Splits that need a path are saved once the user chose one; the reset
        // does not wait for that.
        self.continue_main_window_file(saved, FileFollowUp::Nothing);
        self.complete_reset_request(completion, result);
        self.global_redraw_requested |= result.is_ok();
        reset.complete()
    }

    fn open_main_window_workflow_question(
        &mut self,
        question: WorkflowQuestion,
        completion: WorkflowCompletion,
    ) {
        let conflicts_with_reset = question.conflicts_with_reset();

        let (title, description) = match &question {
            WorkflowQuestion::UpdateTimes(_) => (
                localization::Label::UpdateTimesQuestionTitle,
                localization::Label::UpdateTimesQuestionDescription,
            ),
            WorkflowQuestion::SaveSplits(_) => (
                localization::Label::SaveSplitsQuestionTitle,
                localization::Label::SaveSplitsQuestionDescription,
            ),
            WorkflowQuestion::SaveLayout(_) => (
                localization::Label::SaveLayoutQuestionTitle,
                localization::Label::SaveLayoutQuestionDescription,
            ),
        };

        let buttons = [
            (DialogButtonLabel::Yes, WorkflowAnswer::Yes),
            (DialogButtonLabel::No, WorkflowAnswer::No),
            (DialogButtonLabel::Cancel, WorkflowAnswer::Cancel),
        ]
        .into_iter()
        .map(|(label, answer)| {
            let command = match question.clone().answer(answer) {
                // Cancelling a save ends this workflow at the question.
                WorkflowStep::Stop => None,
                step => Some(DialogContinuation::ContinueMainWindowWorkflow(
                    MainWindowWorkflowResponse {
                        step,
                        completion: completion.clone(),
                    },
                )),
            };

            DialogButtonConfig::new(label, command)
        })
        .collect();
        let dialog = WindowKey::new(self.next_dialog_key);

        self.open_question_dialog(
            MAIN_WINDOW_KEY,
            QuestionDialogConfig {
                title: self.ui_state.resolve(title).to_owned(),
                description: self.ui_state.resolve(description).to_owned(),
                buttons,
                default_button: 0,
                cancel_button: Some(2),
            },
        );

        if conflicts_with_reset && self.dialogs.contains_key(&dialog) {
            self.workflow_dialogs.insert(dialog);
        }
    }

    pub fn begin_main_window_workflow(&mut self, workflow: MainWindowWorkflow) {
        let kind = match workflow {
            MainWindowWorkflow::OpenSplits => Kind::Splits,
            MainWindowWorkflow::OpenLayout => Kind::Layout,
            MainWindowWorkflow::Exit => {
                drop(self.request_quit(QuitReason::Application));
                return;
            }
            MainWindowWorkflow::NewSplits
            | MainWindowWorkflow::NewLayout
            | MainWindowWorkflow::Reset => {
                self.begin_workflow(workflow, WorkflowCompletion::None);
                return;
            }
        };

        // A pathless Open is only a chooser request. Its selected document
        // determines which replacement confirmations the workflow needs.
        if let Some(window) = &self.main_window {
            let step = FileStep::choose(window, MainWindowFile::Open(kind));
            self.continue_main_window_file(step, FileFollowUp::Nothing);
        }
    }

    pub fn begin_quit_workflow(&mut self, completion: QuitCompletion) {
        self.begin_workflow(
            MainWindowWorkflow::Exit,
            WorkflowCompletion::Quit(completion),
        );
    }

    /// The document kind chooses the existing replacement policy. Retain the
    /// parsed content in the continuation instead of reopening a native chooser.
    pub fn begin_document_workflow(
        &mut self,
        document: Prepared,
        remaining_files: IntoIter<PathBuf>,
    ) {
        let workflow = match document.kind() {
            Kind::Splits => MainWindowWorkflow::OpenSplits,
            Kind::Layout => MainWindowWorkflow::OpenLayout,
        };

        self.begin_workflow(
            workflow,
            WorkflowCompletion::OpenDocument(OpenRequest::new(document, remaining_files)),
        );
    }

    fn begin_workflow(&mut self, workflow: MainWindowWorkflow, completion: WorkflowCompletion) {
        let step = workflow.begin(None, self.main_window_dialog_state());
        self.continue_main_window_workflow(MainWindowWorkflowResponse { step, completion });
    }

    pub fn begin_main_window_reset(
        &mut self,
        update_times: Option<bool>,
        completion: ResetRequestCompletion,
    ) {
        // A second reset cannot safely bypass an outstanding decision about
        // this run's best times or saves. Other dialogs are unrelated, and
        // game-time/variable updates continue even while this question is open.
        // An open file chooser may be such a save, and a reset that saves on
        // its own could need a second chooser.
        if !self.workflow_dialogs.is_empty() || self.file_choice.is_some() {
            completion.complete(Err(event::Error::Busy));
            return;
        }

        let step = MainWindowWorkflow::Reset.begin(update_times, self.main_window_dialog_state());
        self.continue_main_window_workflow(MainWindowWorkflowResponse {
            step,
            completion: WorkflowCompletion::Reset(completion),
        });
    }

    pub fn continue_main_window_workflow(&mut self, response: MainWindowWorkflowResponse) {
        let MainWindowWorkflowResponse {
            mut step,
            completion,
        } = response;

        loop {
            step = match step {
                WorkflowStep::CheckSplits(workflow) => match &self.main_window {
                    Some(window) => window.check_workflow_splits(workflow),
                    None => workflow.check_splits(MainWindowDialogState::default(), None),
                },
                WorkflowStep::CheckLayout(workflow) => {
                    let replaces_linked_layout = matches!(&completion, WorkflowCompletion::OpenDocument(request) if request.replaces_linked_layout());
                    match &self.main_window {
                        Some(window) => {
                            window.check_workflow_layout(workflow, replaces_linked_layout)
                        }
                        None => workflow.check_layout(
                            MainWindowDialogState::default(),
                            replaces_linked_layout,
                            None,
                        ),
                    }
                }
                WorkflowStep::Question(question) => {
                    self.open_main_window_workflow_question(question, completion);
                    return;
                }
                WorkflowStep::Save(save) => {
                    // Saving the current splits must precede the workflow's
                    // reset. Only the later reset step may mutate the timer,
                    // after every required save confirmation has finished.
                    let next = if save.requested() {
                        let step = self.main_window_file_step(match save.target() {
                            SaveTarget::Splits(times) => MainWindowAction::SaveSplits(times),
                            SaveTarget::Layout => MainWindowAction::SaveLayout,
                        });

                        // Keep the workflow with the chooser until a path is
                        // selected. Both paths check the same save receipt.
                        if let FileStep::Choose(chooser, file) = step {
                            self.begin_file_choice(
                                MAIN_WINDOW_KEY,
                                chooser,
                                FilePurpose::Main(
                                    file,
                                    FileFollowUp::Workflow { save, completion },
                                ),
                            );
                            return;
                        }

                        self.finish_workflow_save(save, &completion, step)
                    } else {
                        save.complete(true)
                    };
                    let Some(next) = next else { return };

                    self.global_redraw_requested = true;
                    next
                }
                WorkflowStep::Reset(reset) => self.perform_main_window_reset(reset, &completion),
                WorkflowStep::Finish(workflow) => {
                    if let WorkflowCompletion::OpenDocument(request) = completion {
                        self.finish_document_open(request);
                        return;
                    }

                    self.finish_main_window_workflow(workflow);

                    if let WorkflowCompletion::Quit(completion) = completion {
                        // Permission follows logical owner/child cleanup. Native
                        // requesters can now finish termination, while ordinary
                        // window-close callers keep their existing reconciliation.
                        completion.complete(QuitDecision::Allowed);
                    }

                    return;
                }
                WorkflowStep::CancelReset => {
                    self.complete_reset_request(
                        &completion,
                        Err(event::Error::RunnerDecidedAgainstReset),
                    );

                    return;
                }
                WorkflowStep::Stop => return,
            };
        }
    }

    /// Refresh the incoming document first, since it may be the file that was
    /// just written. Concurrent splits can require a new timing decision. A
    /// changed layout link requires only a new save decision for the run.
    pub fn finish_workflow_save(
        &mut self,
        save: WorkflowSave,
        completion: &WorkflowCompletion,
        step: FileStep,
    ) -> Option<WorkflowStep> {
        if !self.refresh_saved_document(completion, &step) {
            return None;
        }

        if let Some(data) = step.saved_splits_data() {
            return Some(save.after_splits_save(data.clone(), step.has_newer_splits()));
        }
        if step.has_newer_splits() {
            return Some(save.reconsider(self.main_window_dialog_state()));
        }

        if step.relinked_run() {
            return Some(save.after_layout_relink());
        }

        save.complete(self.continue_main_window_file(step, FileFollowUp::Nothing))
    }

    /// Let a document waiting to open see what the workflow saved, if it
    /// saved the file that document was read from.
    pub fn refresh_saved_document(
        &mut self,
        completion: &WorkflowCompletion,
        step: &FileStep,
    ) -> bool {
        let WorkflowCompletion::OpenDocument(request) = completion else {
            return true;
        };
        let Some(saved) = step.saved() else {
            return true;
        };

        if let Err(error) = request.refresh_saved(saved, self.ui_state.effective_language()) {
            // Parsing failed before activation. Stop before resetting the live timer.
            if let Some(ready) = request.take() {
                self.report_unreadable_document(
                    ready.document.kind(),
                    ready.document.path(),
                    &*error,
                );
            }
            return false;
        }
        true
    }

    fn finish_main_window_workflow(&mut self, workflow: MainWindowWorkflow) {
        let action = match workflow {
            MainWindowWorkflow::Reset => return,
            MainWindowWorkflow::NewSplits => MainWindowAction::NewSplits,
            // Open actions consume their prepared document in the completion above.
            MainWindowWorkflow::OpenSplits | MainWindowWorkflow::OpenLayout => return,
            MainWindowWorkflow::NewLayout => MainWindowAction::NewLayout,
            MainWindowWorkflow::Exit => {
                self.close_window(MAIN_WINDOW_KEY);
                return;
            }
        };

        self.global_redraw_requested |= self.perform_main_window_action(action);
    }
}
