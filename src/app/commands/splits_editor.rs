//! Applies splits-editor requests to application-owned run/runtime workflows.
//! Content owns drafts and validation; shared lifetime helpers close its window.
//! UI-thread callers preserve live auto-splitter selection, reconciliation on
//! failure and early returns before opening error dialogs or publishing redraws.

use crate::{
    app::{LiveSplitOne, file_choices::FilePurpose},
    localization,
    window_commands::{MessageDialogKind, SplitsEditorWindowCommand},
    windows::SPLITS_EDITOR_WINDOW_KEY,
};

impl LiveSplitOne {
    pub fn handle_splits_editor_command(&mut self, command: SplitsEditorWindowCommand) {
        match command {
            SplitsEditorWindowCommand::BeginSumOfBestCleaning => {
                self.advance_sum_of_best_cleaning(None)
            }
            SplitsEditorWindowCommand::OpenTextPromptDialog { config } => {
                self.open_text_prompt_dialog(SPLITS_EDITOR_WINDOW_KEY, config)
            }

            SplitsEditorWindowCommand::OpenMessageDialog {
                title,
                description,
                kind,
            } => self.open_message_dialog(SPLITS_EDITOR_WINDOW_KEY, title, description, kind),
            SplitsEditorWindowCommand::Apply {
                run,
                auto_splitter_path,
            } => {
                let result = self.main_window.as_mut().map(|main_window| {
                    let result = main_window.apply_splits_editor_changes(*run, auto_splitter_path);
                    (result, main_window.current_auto_splitter_path())
                });

                match result {
                    Some((Ok(()), _)) => self.close_window(SPLITS_EDITOR_WINDOW_KEY),
                    Some((Err(error), effective_auto_splitter_path)) => {
                        if let Some(window) = self.splits_editor.as_mut() {
                            self.global_redraw_requested |= window
                                .apply_live_auto_splitter_selection(effective_auto_splitter_path);
                        }

                        self.open_message_dialog(
                            SPLITS_EDITOR_WINDOW_KEY,
                            self.ui_state
                                .resolve(localization::Label::ApplySplitsFailedTitle)
                                .to_owned(),
                            error,
                            MessageDialogKind::Error,
                        );
                    }
                    None => {}
                }
            }
            SplitsEditorWindowCommand::Cancel => self.close_window(SPLITS_EDITOR_WINDOW_KEY),
            SplitsEditorWindowCommand::ChooseFile(chooser, file) => self.begin_file_choice(
                SPLITS_EDITOR_WINDOW_KEY,
                chooser,
                FilePurpose::SplitsEditor(file),
            ),
            SplitsEditorWindowCommand::ApplyAutoSplitterSelection { auto_splitter_path } => {
                if let Some(path) = auto_splitter_path {
                    if let Some(editor) = &mut self.splits_editor {
                        editor.prepare_auto_splitter_path(path);
                        self.global_redraw_requested = true;
                    }

                    return;
                }

                let result = self.main_window.as_mut().map(|main_window| {
                    let result = main_window.clear_auto_splitter();
                    (result, main_window.current_auto_splitter_path())
                });

                if let Some((result, effective_auto_splitter_path)) = result {
                    // Mirror the runtime even if unloading reported a stopped
                    // worker; the editor must not retain stale path/settings.
                    if let Some(window) = self.splits_editor.as_mut() {
                        self.global_redraw_requested |=
                            window.apply_live_auto_splitter_selection(effective_auto_splitter_path);
                    }

                    if let Err(error) = result {
                        self.open_message_dialog(
                            SPLITS_EDITOR_WINDOW_KEY,
                            self.ui_state
                                .resolve(localization::Label::AutoSplitterFailedTitle)
                                .to_owned(),
                            error,
                            MessageDialogKind::Error,
                        );
                    }
                }
            }
        }
    }
}
