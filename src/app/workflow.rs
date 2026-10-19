//! Owns existing main-window reset/save/open/exit prompt continuations.
//! Command translation, actual file/timer mutations and dialog construction stay
//! elsewhere; this module sequences their confirmation and completion callbacks.
//! UI-thread callers preserve confirmation, reset-completion, event and save ordering.

use livesplit_core::event;
use livesplit_gui::widgets::WidgetUpdate;

use super::LiveSplitOne;
use crate::{
    config::Config,
    localization,
    timer_command_sink::ResetRequestCompletion,
    window_commands::DialogContinuation,
    windows::{
        DialogButtonConfig, DialogButtonLabel, MAIN_WINDOW_KEY, MainWindow, MainWindowAction,
        MainWindowDialogState, MainWindowWorkflow, MainWindowWorkflowState, QuestionDialogConfig,
        finish_file_action,
    },
};

impl LiveSplitOne {
    fn main_window_dialog_state(&self) -> MainWindowDialogState {
        self.main_window
            .as_ref()
            .map(MainWindow::main_window_dialog_state)
            .unwrap_or_default()
    }

    pub(super) fn perform_main_window_action(&mut self, action: MainWindowAction) -> bool {
        let result = self
            .main_window
            .as_mut()
            .map(|window| window.perform_main_window_action(action))
            .unwrap_or(Ok(false));
        // End the content borrow before constructing a modal owned by that same
        // window. A failed save stops its workflow only after publishing its error.
        finish_file_action(result, |command| {
            self.global_redraw_requested |= self.apply_update(WidgetUpdate::redraw_with(command));
        })
    }

    pub(super) fn complete_reset_request(
        &self,
        completion: &Option<ResetRequestCompletion>,
        result: event::Result,
    ) {
        if let Some(completion) = completion {
            completion.complete(result);
        }
    }

    fn perform_main_window_reset(&mut self, state: &MainWindowWorkflowState) -> bool {
        let update_times = state.update_times.unwrap_or(true);
        let save_splits =
            state.workflow == MainWindowWorkflow::Reset && self.config.read(Config::save_on_reset);
        let (result, saved) = self
            .main_window
            .as_mut()
            .map(|window| window.perform_reset_action(update_times, save_splits))
            .unwrap_or((Err(event::Error::Unsupported), Ok(false)));
        // Saving follows the timer mutation. Report persistence errors now, but
        // keep the actual reset event as the queued caller's completion result.
        finish_file_action(saved, |command| {
            self.global_redraw_requested |= self.apply_update(WidgetUpdate::redraw_with(command));
        });
        self.complete_reset_request(&state.reset_completion, result);
        result.is_ok()
    }

    fn open_main_window_question_dialog(
        &mut self,
        title_label: localization::Label,
        description_label: localization::Label,
        buttons: Vec<DialogButtonConfig>,
    ) {
        self.open_question_dialog(
            MAIN_WINDOW_KEY,
            QuestionDialogConfig {
                title: self.ui_state.resolve(title_label).to_owned(),
                description: self.ui_state.resolve(description_label).to_owned(),
                buttons,
                default_button: 0,
                cancel_button: Some(2),
            },
        );
    }

    fn workflow_requires_reset(workflow: MainWindowWorkflow) -> bool {
        matches!(
            workflow,
            MainWindowWorkflow::Reset
                | MainWindowWorkflow::NewSplits
                | MainWindowWorkflow::OpenSplits
                | MainWindowWorkflow::Exit
        )
    }

    pub(super) fn continue_main_window_workflow_after_splits(
        &mut self,
        state: MainWindowWorkflowState,
    ) {
        if self.main_window_dialog_state().layout_modified
            && matches!(
                state.workflow,
                MainWindowWorkflow::NewLayout
                    | MainWindowWorkflow::OpenLayout
                    | MainWindowWorkflow::Exit
            )
        {
            self.open_main_window_question_dialog(
                localization::Label::SaveLayoutQuestionTitle,
                localization::Label::SaveLayoutQuestionDescription,
                vec![
                    DialogButtonConfig::new(
                        DialogButtonLabel::Yes,
                        Some(DialogContinuation::ConfirmMainWindowSaveLayout {
                            state: state.clone(),
                            save: true,
                        }),
                    ),
                    DialogButtonConfig::new(
                        DialogButtonLabel::No,
                        Some(DialogContinuation::ConfirmMainWindowSaveLayout {
                            state,
                            save: false,
                        }),
                    ),
                    DialogButtonConfig::new(DialogButtonLabel::Cancel, None),
                ],
            );
        } else {
            self.continue_main_window_workflow_after_layout(state);
        }
    }

    pub(super) fn continue_main_window_workflow_after_layout(
        &mut self,
        mut state: MainWindowWorkflowState,
    ) {
        if Self::workflow_requires_reset(state.workflow) && !state.reset_performed {
            self.global_redraw_requested |= self.perform_main_window_reset(&state);
            state.reset_performed = true;
        }

        match state.workflow {
            MainWindowWorkflow::Reset => {}
            MainWindowWorkflow::NewSplits => {
                self.global_redraw_requested |=
                    self.perform_main_window_action(MainWindowAction::NewSplits);
            }
            MainWindowWorkflow::OpenSplits => {
                self.global_redraw_requested |=
                    self.perform_main_window_action(MainWindowAction::OpenSplits);
            }
            MainWindowWorkflow::NewLayout => {
                self.global_redraw_requested |=
                    self.perform_main_window_action(MainWindowAction::NewLayout);
            }
            MainWindowWorkflow::OpenLayout => {
                self.global_redraw_requested |=
                    self.perform_main_window_action(MainWindowAction::OpenLayout);
            }
            MainWindowWorkflow::Exit => {
                self.close_window(MAIN_WINDOW_KEY);
            }
        }
    }

    pub(super) fn begin_main_window_workflow(&mut self, workflow: MainWindowWorkflow) {
        self.begin_main_window_workflow_state(MainWindowWorkflowState {
            workflow,
            update_times: None,
            reset_performed: false,
            reset_completion: None,
        });
    }

    pub(super) fn begin_main_window_workflow_state(
        &mut self,
        initial_state: MainWindowWorkflowState,
    ) {
        // FIXME: The save-before-reset/open/close flows are state machines, but
        // they are encoded as a chain of `continue_*` methods plus follow-up
        // `DialogContinuation`s. That matches the original port closely, yet it makes
        // it difficult to see which dialogs belong to which workflow and which
        // side effects have already happened. Replace this with explicit
        // workflow objects (or a tiny state-machine enum per workflow) that can
        // be unit-tested independently from the window registry.
        if Self::workflow_requires_reset(initial_state.workflow)
            && self
                .main_window_dialog_state()
                .current_attempt_has_new_best_times
            && initial_state.update_times.is_none()
        {
            self.open_main_window_question_dialog(
                localization::Label::UpdateTimesQuestionTitle,
                localization::Label::UpdateTimesQuestionDescription,
                vec![
                    DialogButtonConfig::new(
                        DialogButtonLabel::Yes,
                        Some(DialogContinuation::ConfirmMainWindowReset(
                            MainWindowWorkflowState {
                                update_times: Some(true),
                                ..initial_state.clone()
                            },
                        )),
                    ),
                    DialogButtonConfig::new(
                        DialogButtonLabel::No,
                        Some(DialogContinuation::ConfirmMainWindowReset(
                            MainWindowWorkflowState {
                                update_times: Some(false),
                                ..initial_state.clone()
                            },
                        )),
                    ),
                    DialogButtonConfig::new(
                        DialogButtonLabel::Cancel,
                        Some(DialogContinuation::CancelMainWindowWorkflow(
                            initial_state.clone(),
                        )),
                    ),
                ],
            );
            return;
        }

        self.continue_main_window_workflow_after_reset(initial_state);
    }

    pub(super) fn continue_main_window_workflow_after_reset(
        &mut self,
        state: MainWindowWorkflowState,
    ) {
        if self.main_window_dialog_state().splits_modified
            && matches!(
                state.workflow,
                MainWindowWorkflow::NewSplits
                    | MainWindowWorkflow::OpenSplits
                    | MainWindowWorkflow::Exit
            )
        {
            self.open_main_window_question_dialog(
                localization::Label::SaveSplitsQuestionTitle,
                localization::Label::SaveSplitsQuestionDescription,
                vec![
                    DialogButtonConfig::new(
                        DialogButtonLabel::Yes,
                        Some(DialogContinuation::ConfirmMainWindowSaveSplits {
                            state: state.clone(),
                            save: true,
                        }),
                    ),
                    DialogButtonConfig::new(
                        DialogButtonLabel::No,
                        Some(DialogContinuation::ConfirmMainWindowSaveSplits {
                            state,
                            save: false,
                        }),
                    ),
                    DialogButtonConfig::new(DialogButtonLabel::Cancel, None),
                ],
            );
        } else {
            self.continue_main_window_workflow_after_splits(state);
        }
    }
}
