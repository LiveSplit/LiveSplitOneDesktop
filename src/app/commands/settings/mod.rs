//! Applies Settings results to persisted preferences and live window inputs.
//! Control validation belongs to content; persistence and hotkey application keep
//! their existing success/error ordering. A failed apply leaves Settings open,
//! and closing it restores persisted inputs through the common lifetime path.

#[cfg(test)]
pub mod tests;

use crate::{
    app::{LiveSplitOne, windows::links::DialogLink},
    integrations::the_run,
    localization,
    storage::config::SettingsPreferences,
    ui::{
        commands::{MessageDialogKind, SettingsWindowCommand},
        windows::SETTINGS_WINDOW_KEY,
    },
};

impl LiveSplitOne {
    pub fn handle_settings_command(&mut self, command: SettingsWindowCommand) {
        match command {
            SettingsWindowCommand::OpenTheRunSetup => {
                self.open_dialog_link(DialogLink::TheRunSetup, the_run::SETUP_URL)
            }
            SettingsWindowCommand::RequestHotkeyAccess => {
                // A delayed command from a closed window cannot prompt. Do not
                // retain a Settings content borrow while the OS handles access.
                if self.settings_window.is_none() {
                    return;
                }

                if let Some(main) = &mut self.main_window {
                    if main.hotkey_permission_help().is_none() {
                        return;
                    }

                    main.request_hotkey_access();
                    let help = main.hotkey_permission_help();
                    let resolver = main.hotkey_display_resolver();

                    if let Some(settings) = &mut self.settings_window {
                        settings.set_hotkey_display_resolver(Some(resolver));
                        settings.set_hotkey_permission_help(help);
                    }
                }
            }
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
                speedrun_com,
                the_run,
            } => {
                let result = self
                    .main_window
                    .as_mut()
                    .map(|main_window| main_window.apply_hotkey_config(hotkeys));

                match result {
                    Some(Ok(())) => {
                        let resolved_lang = self.ui_state.automatic_language.resolve(lang);
                        let saved = self.config.update(|config| {
                            config.apply_settings(
                                SettingsPreferences {
                                    hotkeys,
                                    lang,
                                    theme,
                                    always_on_top,
                                    save_on_reset,
                                    hardware_acceleration,
                                    speedrun_com,
                                    the_run,
                                },
                                resolved_lang,
                            )
                        });

                        if let Some(main_window) = &self.main_window {
                            main_window.apply_the_run_settings();
                        }

                        if let Some(editor) = &mut self.splits_editor {
                            editor.configure_speedrun_com(speedrun_com);
                        }

                        self.apply_ui_preferences(lang, theme);
                        self.finish_settings_save(saved.map_err(|error| error.to_string()));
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
            SettingsWindowCommand::ChooseImage(handle) => {
                self.begin_image_choice(SETTINGS_WINDOW_KEY, handle);
            }
            SettingsWindowCommand::OpenMessageDialog {
                title,
                description,
                kind,
            } => {
                self.open_message_dialog(SETTINGS_WINDOW_KEY, title, description, kind);
            }
        }
    }

    /// Complete persistence after session settings and live inputs are applied.
    /// Failure keeps Settings open for a retry; closing it later retains the
    /// already-applied session values, just as a successful Apply would.
    pub fn finish_settings_save(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => self.close_window(SETTINGS_WINDOW_KEY),
            Err(error) => self.open_message_dialog(
                SETTINGS_WINDOW_KEY,
                self.ui_state
                    .resolve(localization::Label::SaveSettingsFailedTitle)
                    .to_owned(),
                format!(
                    "{}\n\n{error}",
                    self.ui_state
                        .resolve(localization::Label::SaveSettingsFailedDescription)
                ),
                MessageDialogKind::Error,
            ),
        }
    }
}
