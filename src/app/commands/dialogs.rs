//! Consumes typed dialog responses and sequences their workflow continuations.
//! Content owns button/text input; the application owns close and validation
//! effects. Close a message dialog before following its response, preserving the
//! cleaning state only for an explicit response rather than manual dismissal.

use super::super::LiveSplitOne;
use crate::{
    localization,
    window_commands::{
        DialogContinuation, MessageDialogCommand, MessageDialogKind, TextPromptCommand,
        TextPromptSubmit,
    },
};

impl LiveSplitOne {
    pub(super) fn handle_message_dialog_command(&mut self, command: MessageDialogCommand) {
        let MessageDialogCommand { dialog, next } = command;
        let preserve_sum_of_best_cleaning = matches!(
            next.as_ref(),
            Some(DialogContinuation::RespondSumOfBestCleaning(_))
        );
        let saved_sum_of_best_cleaning = preserve_sum_of_best_cleaning
            .then(|| self.sum_of_best_cleaning.take())
            .flatten();
        self.close_window(dialog);
        if let Some(state) = saved_sum_of_best_cleaning
            && self.sum_of_best_cleaning.is_none()
        {
            // Button-driven responses intentionally keep the cleaning
            // workflow alive across dialog windows. Only manual dialog
            // dismissal should behave like cancel.
            self.sum_of_best_cleaning = Some(state);
        }
        if let Some(next) = next {
            self.handle_dialog_continuation(next);
        }
    }

    fn handle_dialog_continuation(&mut self, command: DialogContinuation) {
        match command {
            DialogContinuation::ContinueMainWindowWorkflow(response) => {
                self.continue_main_window_workflow(response);
            }
            DialogContinuation::RespondSumOfBestCleaning(decision) => {
                self.advance_sum_of_best_cleaning(Some(decision));
            }
        }
    }

    pub(super) fn handle_text_prompt_command(&mut self, command: TextPromptCommand) {
        match command {
            TextPromptCommand::Submit {
                dialog,
                submit,
                text,
            } => {
                let error_title = match &submit {
                    TextPromptSubmit::AddVariable => self
                        .ui_state
                        .resolve(localization::Label::AddVariable)
                        .to_owned(),
                    TextPromptSubmit::RenameComparison { .. } => self
                        .ui_state
                        .resolve(localization::Label::RenameComparison)
                        .to_owned(),
                    _ => self
                        .ui_state
                        .resolve(localization::Label::ComparisonsMenu)
                        .to_owned(),
                };
                let result = self
                    .splits_editor
                    .as_mut()
                    .map(|window| window.submit_text_prompt(submit, text));
                match result {
                    Some(Ok(())) => {
                        self.close_window(dialog);
                        self.global_redraw_requested = true;
                    }
                    Some(Err(error)) => self.open_message_dialog(
                        dialog,
                        error_title,
                        error,
                        MessageDialogKind::Error,
                    ),
                    None => self.close_window(dialog),
                }
            }
            TextPromptCommand::Close(dialog) => self.close_window(dialog),
        }
    }
}
