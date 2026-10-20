//! Routes owned window requests after content handling has released its borrow.
//! Concrete content and native resources stay outside this module. Child handlers
//! retain workflow ordering, failure returns and per-window effects; this router
//! only selects their typed vocabulary and preserves widget redraw metadata.

use crate::{
    app::{LiveSplitOne, window_dispatch::WindowCommand},
    window_commands::{AboutWindowCommand, LayoutEditorWindowCommand},
    windows::{ABOUT_WINDOW_KEY, LAYOUT_EDITOR_WINDOW_KEY},
};
use livesplit_gui::widgets::Update;

mod dialogs;
mod main_window;
mod settings;
mod splits_editor;

impl LiveSplitOne {
    fn handle_command(&mut self, command: WindowCommand) {
        match command {
            WindowCommand::Main(command) => self.handle_main_window_command(command),
            WindowCommand::SplitsEditor(command) => self.handle_splits_editor_command(command),
            WindowCommand::Settings(command) => self.handle_settings_command(command),
            WindowCommand::MessageDialog(command) => self.handle_message_dialog_command(command),
            WindowCommand::TextPrompt(command) => self.handle_text_prompt_command(command),
            WindowCommand::LayoutEditor(command) => match command {
                LayoutEditorWindowCommand::Close { apply } => self.close_layout_editor(apply),
                LayoutEditorWindowCommand::OpenMessageDialog {
                    title,
                    description,
                    kind,
                } => {
                    self.open_message_dialog(LAYOUT_EDITOR_WINDOW_KEY, title, description, kind);
                }
            },
            WindowCommand::About(AboutWindowCommand::Close) => self.close_window(ABOUT_WINDOW_KEY),
            WindowCommand::About(AboutWindowCommand::OpenMessageDialog {
                title,
                description,
                kind,
            }) => {
                self.open_message_dialog(ABOUT_WINDOW_KEY, title, description, kind);
            }
        }
    }

    pub fn apply_update<C: Into<WindowCommand>>(&mut self, update: Update<C>) -> bool {
        if let Some(command) = update.message {
            self.handle_command(command.into());
        }

        update.needs_redraw
    }
}
