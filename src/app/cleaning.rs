//! Owns the existing Sum-of-Best prompt continuation and replayed-decision handling.
//! The core cleaner and editor perform the domain work; app dialog/close helpers
//! manage window widgets and logical ownership. The GUI runner owns native windows.
//! UI-thread callers preserve owned cleanup tokens between responses and retain
//! the existing apply/skip/cancel and redraw/publication order.

use super::LiveSplitOne;
use crate::{
    localization,
    window_commands::DialogContinuation,
    windows::{
        DialogButtonConfig, DialogButtonLabel, MessageDialogKind, QuestionDialogConfig,
        SPLITS_EDITOR_WINDOW_KEY, SumOfBestCleaningDecision,
    },
};

impl LiveSplitOne {
    pub(super) fn advance_sum_of_best_cleaning(
        &mut self,
        decision: Option<SumOfBestCleaningDecision>,
    ) {
        // The Sum of Best cleaner in livesplit-core borrows the editor while it
        // is iterating. Our dialogs are separate OS windows that answer
        // asynchronously, so we intentionally recreate the cleaner after every
        // response by replaying decisions against a snapshot, keeping only
        // owned cleanup tokens and decisions in app state.
        let Some(window) = self.splits_editor.as_mut() else {
            self.sum_of_best_cleaning = None;
            return;
        };

        let mut state = self.sum_of_best_cleaning.take().unwrap_or_default();

        match decision {
            Some(SumOfBestCleaningDecision::Apply) => {
                if let Some(clean_up) = state.current.take() {
                    state.saw_any_potential_clean_up = true;
                    state.decisions.push(true);
                    window.apply_sum_of_best_clean_up(clean_up.1);
                    self.global_redraw_requested = true;
                }
            }
            Some(SumOfBestCleaningDecision::Skip) => {
                if state.current.take().is_some() {
                    state.saw_any_potential_clean_up = true;
                    state.decisions.push(false);
                }
            }
            Some(SumOfBestCleaningDecision::Cancel) => return,
            None => {}
        }

        let Some(next_clean_up) = state.next(window.run(), self.ui_state.effective_language())
        else {
            if !state.saw_any_potential_clean_up {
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
            }
            return;
        };

        let description = next_clean_up.0.clone();
        state.current = Some(next_clean_up);
        self.sum_of_best_cleaning = Some(state);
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
