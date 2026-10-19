//! Applies Settings results to persisted preferences and live window inputs.
//! Control validation belongs to content; persistence and hotkey application keep
//! their existing success/error ordering. A failed apply leaves Settings open,
//! and closing it restores persisted inputs through the common lifetime path.

use super::super::LiveSplitOne;
use crate::{
    localization,
    window_commands::{MessageDialogKind, SettingsWindowCommand},
    windows::SETTINGS_WINDOW_KEY,
};

impl LiveSplitOne {
    pub(super) fn handle_settings_command(&mut self, command: SettingsWindowCommand) {
        match command {
            SettingsWindowCommand::PreviewUiPreferences { lang, theme } => {
                self.preview_ui_preferences(lang, theme);
            }
            SettingsWindowCommand::ApplySettings {
                hotkeys,
                lang,
                theme,
                always_on_top,
                save_on_reset,
                hardware_acceleration,
                the_run,
            } => {
                let result = self
                    .main_window
                    .as_mut()
                    .map(|main_window| main_window.apply_hotkey_config(hotkeys));
                match result {
                    Some(Ok(())) => {
                        self.config.update(|config| {
                            config.set_the_run_settings(the_run);
                            config.apply_settings(
                                hotkeys,
                                lang,
                                theme,
                                always_on_top,
                                save_on_reset,
                                hardware_acceleration,
                            )
                        });
                        if let Some(main_window) = &self.main_window {
                            main_window.apply_the_run_settings();
                        }
                        self.apply_ui_preferences(lang, theme);
                        self.close_window(SETTINGS_WINDOW_KEY);
                    }
                    Some(Err(error)) => self.open_message_dialog(
                        SETTINGS_WINDOW_KEY,
                        self.ui_state
                            .resolve(localization::Label::ApplyHotkeysFailedTitle)
                            .to_owned(),
                        error,
                        MessageDialogKind::Error,
                    ),
                    None => {}
                }
            }
            SettingsWindowCommand::Close => self.close_window(SETTINGS_WINDOW_KEY),
            SettingsWindowCommand::OpenMessageDialog {
                title,
                description,
                kind,
            } => {
                self.open_message_dialog(SETTINGS_WINDOW_KEY, title, description, kind);
            }
        }
    }
}
