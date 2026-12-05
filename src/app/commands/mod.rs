//! Applies the commands that window content returns from its event handling.
//!
//! Content returns a command instead of acting on the application itself,
//! and a command is applied only after the content's borrow ends, because it
//! may close that window or change another one. This module routes each
//! window's command type to its handler. The main window, the splits editor
//! and Settings have a child module each, and message dialogs and text
//! prompts share one; the few commands of the auto splitter settings, the
//! layout editor and About are handled right here.

#[cfg(test)]
pub mod tests;

use crate::{
    app::{
        LiveSplitOne,
        operations::file_choices::FilePurpose,
        windows::{dispatch::WindowCommand, links::DialogLink},
    },
    ui::{
        commands::{AboutWindowCommand, AutoSplitterWindowCommand, LayoutEditorWindowCommand},
        windows::{ABOUT_WINDOW_KEY, AUTO_SPLITTER_WINDOW_KEY, LAYOUT_EDITOR_WINDOW_KEY},
    },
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
            WindowCommand::AutoSplitter(command) => match command {
                AutoSplitterWindowCommand::FocusChanged => self.sync_main_window_dialog_state(),
                AutoSplitterWindowCommand::Close => self.close_window(AUTO_SPLITTER_WINDOW_KEY),
                AutoSplitterWindowCommand::ChooseFile(chooser, key) => self.begin_file_choice(
                    AUTO_SPLITTER_WINDOW_KEY,
                    chooser,
                    FilePurpose::AutoSplitterSetting(key),
                ),
                AutoSplitterWindowCommand::Apply => {
                    if let (Some(main), Some(window)) =
                        (&self.main_window, &mut self.auto_splitter_settings)
                    {
                        if window.apply(&main.auto_splitting_runtime()) {
                            main.sync_live_auto_splitter_settings_into_timer();
                        } else {
                            self.close_window(AUTO_SPLITTER_WINDOW_KEY);
                        }
                    }
                }
            },
            WindowCommand::Settings(command) => self.handle_settings_command(command),
            WindowCommand::MessageDialog(command) => self.handle_message_dialog_command(command),
            WindowCommand::TextPrompt(command) => self.handle_text_prompt_command(command),
            WindowCommand::LayoutEditor(command) => match command {
                LayoutEditorWindowCommand::Close { apply } => self.close_layout_editor(apply),
                LayoutEditorWindowCommand::ChooseImage(handle, path) => {
                    self.select_background_image(LAYOUT_EDITOR_WINDOW_KEY, handle, path);
                }
            },
            WindowCommand::About(AboutWindowCommand::Close) => self.close_window(ABOUT_WINDOW_KEY),
            WindowCommand::About(AboutWindowCommand::OpenLink(url)) => {
                self.open_dialog_link(DialogLink::About, &url);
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
