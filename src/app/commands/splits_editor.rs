//! Applies splits-editor requests to application-owned run/runtime workflows.
//! Content owns drafts and validation; shared lifetime helpers close its window.
//! The UI thread publishes the editor's module only after run replacement succeeds.

use crate::{
    app::{LiveSplitOne, workflows::file_choices::FilePurpose},
    localization,
    ui::{
        commands::{MessageDialogKind, SplitsEditorWindowCommand},
        windows::{AcceptedAutoSplitter, SPLITS_EDITOR_WINDOW_KEY},
    },
};

impl LiveSplitOne {
    pub fn handle_splits_editor_command(&mut self, command: SplitsEditorWindowCommand) {
        match command {
            SplitsEditorWindowCommand::BeginSumOfBestCleaning => {
                self.advance_sum_of_best_cleaning(None)
            }
            SplitsEditorWindowCommand::OpenPromptDialog(config) => {
                self.open_prompt_dialog(SPLITS_EDITOR_WINDOW_KEY, config);
            }

            SplitsEditorWindowCommand::OpenMessageDialog {
                title,
                description,
                kind,
            } => {
                self.open_message_dialog(SPLITS_EDITOR_WINDOW_KEY, title, description, kind);
            }
            SplitsEditorWindowCommand::Apply { run } => {
                let (Some(main), Some(editor)) = (&mut self.main_window, &mut self.splits_editor)
                else {
                    return;
                };

                match main.replace_run(*run) {
                    Ok(()) => {
                        match editor.commit_auto_splitter() {
                            AcceptedAutoSplitter::KeepCurrent => {
                                main.sync_live_auto_splitter_settings_into_timer();
                            }
                            AcceptedAutoSplitter::Disable => main.unload_auto_splitter(),
                            AcceptedAutoSplitter::Activate(candidate) => {
                                main.adopt_auto_splitter(candidate)
                            }
                        }

                        self.close_window(SPLITS_EDITOR_WINDOW_KEY);
                    }
                    Err(error) => {
                        self.open_message_dialog(
                            SPLITS_EDITOR_WINDOW_KEY,
                            self.ui_state
                                .resolve(localization::Label::ApplySplitsFailedTitle)
                                .to_owned(),
                            error,
                            MessageDialogKind::Error,
                        );
                    }
                }
            }
            SplitsEditorWindowCommand::Cancel => self.close_window(SPLITS_EDITOR_WINDOW_KEY),
            SplitsEditorWindowCommand::ChooseFile(chooser, file) => self.begin_file_choice(
                SPLITS_EDITOR_WINDOW_KEY,
                chooser,
                FilePurpose::SplitsEditor(file),
            ),
        }
    }
}
