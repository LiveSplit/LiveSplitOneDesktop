//! The native file chooser the application has open, and what its answer
//! continues.
//!
//! Windows describe a chooser and what its answer is for; this module shows
//! it through the requesting window's modal host, keeps the purpose with the
//! pending answer and routes the answer once it arrived. The answer always
//! arrives in a later wake, on every platform, so workflows that wait for a
//! path suspend here and resume with the same completion they would have used.
//!
//! One chooser is open at a time. The runtime withholds input from every
//! window while it is, and `has_auxiliary_windows` counts it, so hotkeys stay
//! suspended and external documents and the menu bar wait. Reset requests
//! report busy instead of starting a workflow that could need a second one.

use crate::{
    app::LiveSplitOne,
    file_dialog,
    localization::Label,
    run_workflow::WorkflowSave,
    window_commands::{MainWindowWorkflowResponse, MessageDialogKind, WorkflowCompletion},
    windows::{
        FileStep, ImageRow, LAYOUT_EDITOR_WINDOW_KEY, MAIN_WINDOW_KEY, MainWindowFile,
        SETTINGS_WINDOW_KEY, SplitsEditorFile, background_image_chooser, finish_file_action,
    },
};
use livesplit_gui::{
    WindowKey, diagnostics,
    file_chooser::{ChooserFailure, FailureReason, FileChoice, FileChooser, PendingFile},
    widgets::Update,
};
use std::path::PathBuf;

#[cfg(test)]
mod tests;

/// What a chosen path is for.
pub enum FilePurpose {
    Main(MainWindowFile, FileFollowUp),
    SplitsEditor(SplitsEditorFile),
    AutoSplitterSetting(String),
    /// A settings image row of the window that asked.
    Image(ImageRow),
}

/// What continues once a main window file operation finished.
pub enum FileFollowUp {
    Nothing,
    /// A workflow that asked to save first, and goes on only if that worked.
    Workflow {
        save: WorkflowSave,
        completion: WorkflowCompletion,
    },
}

/// The chooser that is open, the window it belongs to, and its purpose.
pub struct FileChoiceInProgress {
    // Declared first: dropping the choice closes the chooser before the
    // purpose, and a workflow completion with it, is released.
    pending: PendingFile,
    owner: WindowKey,
    purpose: FilePurpose,
}

impl LiveSplitOne {
    /// Continue a main window file step: report a finished one, or show its
    /// chooser with `follow_up` waiting for the answer. Returns whether the
    /// operation finished and succeeded now; a chooser is never a success yet.
    pub fn continue_main_window_file(&mut self, step: FileStep, follow_up: FileFollowUp) -> bool {
        match step {
            FileStep::Finished(result) => finish_file_action(result, |command| {
                self.global_redraw_requested |= self.apply_update(Update::redraw_with(command));
            }),
            FileStep::Choose(chooser, file) => {
                self.begin_file_choice(
                    MAIN_WINDOW_KEY,
                    chooser,
                    FilePurpose::Main(file, follow_up),
                );
                false
            }
        }
    }

    /// Show `chooser` for `owner`. Its answer continues `purpose` in a later
    /// wake; if it cannot be shown, the failure does so right away.
    pub fn begin_file_choice(
        &mut self,
        owner: WindowKey,
        chooser: FileChooser,
        purpose: FilePurpose,
    ) {
        if self.file_choice.is_some() {
            // Input is withheld and reset requests report busy while a
            // chooser is open, so nothing should ask for a second one.
            diagnostics::report(format_args!(
                "Ignored a file chooser request while another one is open"
            ));
            return;
        }

        let (Some(host), Some(executor)) = (
            self.modal_hosts.get(&owner).cloned(),
            self.background.clone(),
        ) else {
            // The window closed, or the runtime has not started yet.
            self.finish_file_choice(
                owner,
                purpose,
                FileChoice::Failed(ChooserFailure::new(
                    FailureReason::Unavailable,
                    "the window has no native window",
                )),
            );
            return;
        };

        // Windows and AppKit choosers run their own event loop inside
        // `choose_file` until the user answered, so global hotkeys are
        // suspended before it, or typing a file name could split. The
        // dialog-state sync below keeps them suspended until the answer was
        // taken, which is all the portal chooser needs.
        self.set_main_window_hotkeys_suspended(true);
        let pending = host.choose_file(chooser, &executor);
        self.file_choice = Some(FileChoiceInProgress {
            pending,
            owner,
            purpose,
        });
        self.sync_main_window_dialog_state();
    }

    /// Show the image chooser for a settings row of `owner`.
    pub fn begin_image_choice(&mut self, owner: WindowKey, row: ImageRow) {
        let chooser = background_image_chooser(self.ui_state.effective_language());
        self.begin_file_choice(owner, chooser, FilePurpose::Image(row));
    }

    /// Continue the open chooser's purpose if its answer arrived.
    pub fn take_file_choice_answer(&mut self) {
        let Some(FileChoiceInProgress {
            pending,
            owner,
            purpose,
        }) = self.file_choice.take()
        else {
            return;
        };

        // Taking the answer consumes the chooser and its modal state, so
        // continuing may start the next chooser.
        let answer = match pending.into_answer() {
            Ok(answer) => answer,
            Err(pending) => {
                self.file_choice = Some(FileChoiceInProgress {
                    pending,
                    owner,
                    purpose,
                });
                return;
            }
        };

        self.sync_main_window_dialog_state();
        self.finish_file_choice(owner, purpose, answer);
        self.global_redraw_requested = true;
    }

    /// Give up on the open chooser if it belongs to `owner`, which is closing.
    pub fn abandon_file_choice_of(&mut self, owner: WindowKey) {
        if self
            .file_choice
            .as_ref()
            .is_some_and(|choice| choice.owner == owner)
        {
            self.file_choice = None;
        }
    }

    fn finish_file_choice(&mut self, owner: WindowKey, purpose: FilePurpose, choice: FileChoice) {
        let path = match choice {
            FileChoice::Selected(path) => Some(path),
            FileChoice::Cancelled => None,
            FileChoice::Failed(failure) => {
                // The detail can name protocol internals or paths, so the user
                // is told the reason and the detail goes to diagnostics.
                diagnostics::report(format_args!("File chooser failed: {}", failure.detail));
                let description = match failure.reason {
                    FailureReason::Unavailable => Label::FileChooserUnavailable,
                    FailureReason::Interrupted => Label::FileChooserInterrupted,
                    FailureReason::NotLocal => Label::FileChooserNotLocal,
                };
                self.open_message_dialog(
                    owner,
                    self.ui_state
                        .resolve(Label::FileChooserFailedTitle)
                        .to_owned(),
                    self.ui_state.resolve(description).to_owned(),
                    MessageDialogKind::Error,
                );
                None
            }
        };

        match purpose {
            FilePurpose::Main(file, follow_up) => {
                self.finish_main_window_file(file, follow_up, path)
            }
            FilePurpose::SplitsEditor(file) => {
                let Some(path) = path else { return };
                let update = self
                    .splits_editor
                    .as_mut()
                    .map(|editor| editor.finish_file_choice(file, path))
                    .unwrap_or_else(Update::none);
                self.global_redraw_requested |= self.apply_update(update);
            }
            FilePurpose::AutoSplitterSetting(key) => {
                if let (Some(path), Some(window)) = (path, &mut self.auto_splitter_settings) {
                    self.global_redraw_requested |= window.select_file(&key, &path);
                }
            }
            FilePurpose::Image(row) => {
                let Some(path) = path else { return };
                self.finish_image_choice(owner, row, path);
            }
        }
    }

    fn finish_main_window_file(
        &mut self,
        file: MainWindowFile,
        follow_up: FileFollowUp,
        path: Option<PathBuf>,
    ) {
        let succeeded = match path {
            Some(path) => {
                let Some(window) = self.main_window.as_mut() else {
                    return;
                };
                let result = match file {
                    MainWindowFile::Open(kind) => {
                        // Read the selected file before any prompts or reset. Only
                        // validated splits can say whether a layout will be replaced.
                        self.open_document(kind, path);
                        return;
                    }
                    MainWindowFile::SaveSplits(times) => window.save_splits_to(path, times),
                    MainWindowFile::SaveLayout => window.save_layout_to(path),
                };
                let step = FileStep::Finished(result);
                if let FileFollowUp::Workflow { completion, .. } = &follow_up
                    && !self.refresh_saved_document(completion, &step)
                {
                    return;
                }
                self.continue_main_window_file(step, FileFollowUp::Nothing)
            }
            None => false,
        };

        let FileFollowUp::Workflow { save, completion } = follow_up else {
            return;
        };

        if let Some(step) = save.complete(succeeded) {
            self.global_redraw_requested = true;
            self.continue_main_window_workflow(MainWindowWorkflowResponse { step, completion });
        }
    }

    /// Apply the settings rows of `owner` after one of them changed outside
    /// its window's own events.
    fn apply_settings_controls(&mut self, owner: WindowKey) {
        match owner {
            LAYOUT_EDITOR_WINDOW_KEY => {
                if let Some(editor) = &mut self.layout_editor {
                    self.global_redraw_requested |= editor.apply_settings_controls();
                }
            }
            SETTINGS_WINDOW_KEY => {
                if let Some(window) = &mut self.settings_window {
                    let update = window.apply_settings_controls();
                    self.global_redraw_requested |= self.apply_update(update);
                }
            }
            _ => diagnostics::report(format_args!(
                "Window {owner:?} has no settings rows to apply"
            )),
        }
    }

    /// Select the chosen image in `row` of `owner`'s settings and apply it as
    /// the window does for its other controls, or report why it is unreadable.
    fn finish_image_choice(&mut self, owner: WindowKey, row: ImageRow, path: PathBuf) {
        match file_dialog::read_image(&path) {
            Ok(bytes) => {
                let selected = match owner {
                    LAYOUT_EDITOR_WINDOW_KEY => self
                        .layout_editor
                        .as_ref()
                        .and_then(|editor| editor.select_image(row, bytes)),
                    SETTINGS_WINDOW_KEY => self
                        .settings_window
                        .as_ref()
                        .and_then(|window| window.select_image(row, bytes)),
                    _ => None,
                };

                match selected {
                    Some(true) => self.apply_settings_controls(owner),
                    Some(false) => {}
                    // The window closed or shows other settings now. The
                    // chooser belongs to the window and closes with it, so
                    // this is not expected.
                    None => diagnostics::report(format_args!(
                        "Window {owner:?} no longer shows image row {row:?}"
                    )),
                }
            }
            Err(description) => self.open_message_dialog(
                owner,
                self.ui_state
                    .resolve(Label::FailedToOpenImageTitle)
                    .to_owned(),
                description,
                MessageDialogKind::Error,
            ),
        }
    }
}
