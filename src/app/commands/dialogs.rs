//! Consumes typed dialog responses and sequences their workflow continuations.
//! Content owns button/text input; the application owns close and validation
//! effects. Close a message dialog before following its response. An answer
//! to the sum of best cleaning question commits the dialog, so the cleaning
//! it continues stays alive, even when that answer is Cancel, which the
//! continuation then carries out. Every other close discards, including
//! buttons without a continuation such as OK or Later; for a dialog the
//! main window owns, that changes nothing.

use crate::{
    app::{LiveSplitOne, windows::lifecycle::Outcome},
    localization,
    ui::commands::{DialogContinuation, MessageDialogCommand, TextPromptCommand, TextPromptSubmit},
};

impl LiveSplitOne {
    pub fn handle_message_dialog_command(&mut self, command: MessageDialogCommand) {
        let MessageDialogCommand { dialog, next } = command;

        // Button-driven responses intentionally keep the cleaning workflow
        // alive across dialog windows. Only manual dialog dismissal should
        // behave like cancel. Match the cleaning continuation itself, so a
        // future splits editor dialog with another continuation does not
        // keep the cleaning by accident.
        let outcome = match next {
            Some(DialogContinuation::RespondSumOfBestCleaning(_)) => Outcome::Commit,
            _ => Outcome::Discard,
        };
        self.close_window_with(dialog, outcome);

        if let Some(next) = next {
            self.handle_dialog_continuation(next);
        }
    }

    fn handle_dialog_continuation(&mut self, command: DialogContinuation) {
        match command {
            DialogContinuation::RestartApplication => self.request_restart(),
            DialogContinuation::ContinueMainWindowWorkflow(response) => {
                self.continue_main_window_workflow(response);
            }
            DialogContinuation::RespondSumOfBestCleaning(decision) => {
                self.advance_sum_of_best_cleaning(Some(decision));
            }
        }
    }

    pub fn handle_text_prompt_command(&mut self, command: TextPromptCommand) {
        let (dialog, error_label, result) = match command {
            TextPromptCommand::Submit {
                dialog,
                submit,
                text,
            } => {
                let error_label = match &submit {
                    TextPromptSubmit::AddVariable => localization::Label::AddVariable,
                    TextPromptSubmit::RenameComparison { .. } => {
                        localization::Label::RenameComparison
                    }
                    // These come from the comparisons menu, which titles
                    // their errors.
                    TextPromptSubmit::Add
                    | TextPromptSubmit::Import { .. }
                    | TextPromptSubmit::GenerateGoal => localization::Label::ComparisonsMenu,
                };
                let result = self
                    .windows
                    .splits_editor_mut()
                    .map(|window| window.submit_text_prompt(submit, text));
                (dialog, error_label, result)
            }
            TextPromptCommand::CopyComparison { dialog, comparison } => (
                dialog,
                localization::Label::CopyComparison,
                self.windows
                    .splits_editor_mut()
                    .map(|window| window.copy_comparison_name(&comparison)),
            ),
            TextPromptCommand::Close(dialog) => return self.close_window(dialog),
        };

        match result {
            Some(Ok(())) => {
                self.close_window(dialog);
                self.global_redraw_requested = true;
            }
            Some(Err(error)) => {
                self.open_error(dialog, error_label, error);
            }
            None => self.close_window(dialog),
        }
    }
}
