//! Routes owned window requests after content handling has released its borrow.
//! Concrete content and native resources stay outside this module. Child handlers
//! retain workflow ordering, failure returns and per-window effects; this router
//! only selects their typed vocabulary and preserves widget redraw metadata.

#[cfg(test)]
pub mod tests;

use crate::{
    app::{
        LiveSplitOne,
        windows::{dispatch::WindowCommand, links::DialogLink},
        workflows::file_choices::FilePurpose,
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
