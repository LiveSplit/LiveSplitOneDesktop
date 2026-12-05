//! Applies pure cleaning steps to the editor and localized application dialogs.
//!
//! The workflow owns replay and candidate selection; the editor owns actual run
//! mutations and retained widget rebuilding. UI-thread callers apply accepted
//! cleanup tokens before requesting another candidate, and retain a prompt only
//! while its question is open. Native windows remain owned by the GUI runtime.

use crate::{
    app::LiveSplitOne,
    localization,
    ui::{
        commands::DialogContinuation,
        windows::{
            DialogButtonConfig, DialogButtonLabel, MessageDialogKind, QuestionDialogConfig,
            SPLITS_EDITOR_WINDOW_KEY, SumOfBestCleaningDecision,
        },
    },
    workflows::cleaning::CleaningStep,
};

impl LiveSplitOne {
    pub fn advance_sum_of_best_cleaning(&mut self, decision: Option<SumOfBestCleaningDecision>) {
        // The Sum of Best cleaner in livesplit-core borrows the editor while it
        // is iterating. Our dialogs are separate OS windows that answer
        // asynchronously, so we intentionally recreate the cleaner after every
        // response by replaying decisions against a snapshot, keeping only
        // owned cleanup tokens and decisions in app state.
        let Some(window) = self.windows.splits_editor_mut() else {
            self.pending.sum_of_best_cleaning = None;
            return;
        };

        let mut step = match (self.pending.sum_of_best_cleaning.take(), decision) {
            (Some(prompt), Some(decision)) => prompt.respond(decision),
            (Some(prompt), None) => prompt.repeat(),
            (None, Some(SumOfBestCleaningDecision::Cancel)) => return,
            (None, _) => CleaningStep::start(window.run()),
        };

        loop {
            step = match step {
                CleaningStep::Apply { clean_up, next } => {
                    window.apply_sum_of_best_clean_up(clean_up);
                    self.global_redraw_requested = true;
                    CleaningStep::Continue(next)
                }
                CleaningStep::Continue(replay) => replay.next(self.ui_state.effective_language()),
                CleaningStep::Prompt(prompt) => {
                    let description = prompt.description().to_owned();
                    self.pending.sum_of_best_cleaning = Some(prompt);
                    self.open_sum_of_best_question(description);
                    return;
                }
                CleaningStep::Empty => {
                    self.open_message_dialog(
                        SPLITS_EDITOR_WINDOW_KEY,
                        self.ui_state
                            .resolve(localization::Label::CleaningMenu)
                            .to_owned(),
                        self.ui_state
                            .resolve(localization::Label::NothingToCleanUp)
                            .to_owned(),
                        MessageDialogKind::Info,
                    );

                    return;
                }
                CleaningStep::Finished => return,
            };
        }
    }

    fn open_sum_of_best_question(&mut self, description: String) {
        self.open_question_dialog(
            SPLITS_EDITOR_WINDOW_KEY,
            QuestionDialogConfig {
                title: self
                    .ui_state
                    .resolve(localization::Label::CleanPrompt)
                    .to_owned(),
                description,
                buttons: vec![
                    DialogButtonConfig::new(
                        DialogButtonLabel::Yes,
                        Some(DialogContinuation::RespondSumOfBestCleaning(
                            SumOfBestCleaningDecision::Apply,
                        )),
                    ),
                    DialogButtonConfig::new(
                        DialogButtonLabel::No,
                        Some(DialogContinuation::RespondSumOfBestCleaning(
                            SumOfBestCleaningDecision::Skip,
                        )),
                    ),
                    DialogButtonConfig::new(
                        DialogButtonLabel::Cancel,
                        Some(DialogContinuation::RespondSumOfBestCleaning(
                            SumOfBestCleaningDecision::Cancel,
                        )),
                    ),
                ],
                default_button: 0,
                cancel_button: Some(2),
            },
        );
    }
}
