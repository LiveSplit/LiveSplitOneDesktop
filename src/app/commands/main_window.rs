//! Applies the main window's commands: opening the auxiliary windows, which
//! `windows::open` does, and starting main window workflows, such as reset,
//! opening splits or exit, which may ask to save first.

use crate::{
    app::{
        LiveSplitOne,
        operations::file_choices::{FileFollowUp, FilePurpose},
    },
    ui::{commands::MainWindowCommand, windows::MAIN_WINDOW_KEY},
};

impl LiveSplitOne {
    pub fn handle_main_window_command(&mut self, command: MainWindowCommand) {
        match command {
            MainWindowCommand::LayoutReplaced => {
                if let Some(editor) = self.windows.layout_editor_mut() {
                    editor.document_replaced();
                }
            }
            MainWindowCommand::OpenWindow(window) => self.open_auxiliary_window(window),
            MainWindowCommand::BeginWorkflow(workflow) => self.begin_main_window_workflow(workflow),
            MainWindowCommand::OpenKnown(kind, path) => self.open_document(kind, path),
            MainWindowCommand::ChooseFile(chooser, file) => self.begin_file_choice(
                MAIN_WINDOW_KEY,
                chooser,
                FilePurpose::Main(file, FileFollowUp::Nothing),
            ),
            MainWindowCommand::OpenMessageDialog {
                title,
                description,
                kind,
            } => {
                self.open_message_dialog(MAIN_WINDOW_KEY, title, description, kind);
            }
        }
    }
}
