//! Applies the Settings window's commands: previewing a language or theme,
//! requesting hotkey access, and applying the settings.
//!
//! Applying hands the bindings to the global hotkey hook first. If an
//! existing hook rejects them, an error opens, Settings stays open and
//! nothing is applied. If there is no hook and none can be created, the
//! bindings still apply, for use while the timer is focused. The preferences
//! are then recorded in the in-memory configuration, handed to the open
//! windows and written to disk. A failed write keeps Settings open for a
//! retry, but what was applied stays in effect for this session. Closing
//! Settings restores the configuration's preferences, which undoes a preview
//! that was never applied.

#[cfg(test)]
pub mod tests;

use crate::{
    app::{LiveSplitOne, windows::links::DialogLink},
    integrations::the_run,
    localization,
    platform::capabilities,
    storage::config::{SettingsPreferences, WriteError},
    ui::{
        commands::{
            DialogButtonConfig, DialogButtonLabel, DialogContinuation, QuestionDialogConfig,
            SettingsWindowCommand,
        },
        windows::{MAIN_WINDOW_KEY, SETTINGS_WINDOW_KEY},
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
                if self.windows.settings().is_none() {
                    return;
                }

                if let Some(main) = self.windows.main_mut() {
                    if main.hotkey_permission_help().is_none() {
                        return;
                    }

                    main.request_hotkey_access();
                    let help = main.hotkey_permission_help();
                    let resolver = main.hotkey_display_resolver();

                    if let Some(settings) = self.windows.settings_mut() {
                        settings.set_hotkey_display_resolver(Some(resolver));
                        settings.set_hotkey_permission_help(help);
                    }
                }
            }
            SettingsWindowCommand::PreviewUiPreferences { lang, theme } => {
                self.set_ui_preferences(lang, theme);
            }

            SettingsWindowCommand::ApplySettings(preferences) => {
                let result = self
                    .windows
                    .main_mut()
                    .map(|main_window| main_window.apply_hotkey_config(preferences.hotkeys));

                match result {
                    Some(Ok(())) => {
                        // The rest of the apply needs these after the config
                        // takes the preferences.
                        let SettingsPreferences {
                            lang,
                            theme,
                            save_on_reset,
                            hardware_acceleration,
                            speedrun_com,
                            ..
                        } = preferences;
                        let saved = self
                            .config
                            .update(|config| config.apply_settings(preferences));

                        if let Some(main_window) = self.windows.main() {
                            main_window.apply_the_run_settings();
                            main_window.reset_saves().set_enabled(save_on_reset);
                        }

                        if let Some(editor) = self.windows.splits_editor_mut() {
                            editor.configure_speedrun_com(speedrun_com);
                        }

                        self.set_ui_preferences(lang, theme);
                        self.finish_settings_save(saved.map(|()| hardware_acceleration));
                    }
                    Some(Err(error)) => {
                        // The hotkey library's diagnostic is technical text
                        // shown verbatim; only the title is application text.
                        self.open_error(
                            SETTINGS_WINDOW_KEY,
                            localization::Label::ApplyHotkeysFailedTitle,
                            error.to_string(),
                        );
                    }
                    None => {}
                }
            }
            SettingsWindowCommand::Close => self.close_window(SETTINGS_WINDOW_KEY),
            SettingsWindowCommand::ChooseImage(handle, path) => {
                self.select_background_image(SETTINGS_WINDOW_KEY, handle, path);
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
    pub fn finish_settings_save(&mut self, result: Result<bool, WriteError>) {
        match result {
            Ok(hardware_acceleration) => {
                self.close_window(SETTINGS_WINDOW_KEY);
                let previous = std::mem::replace(
                    &mut self.ui_state.saved_hardware_acceleration,
                    hardware_acceleration,
                );
                if previous != hardware_acceleration
                    && self.ui_state.startup_hardware_acceleration != hardware_acceleration
                    && capabilities::HARDWARE_ACCELERATION_RELAUNCH.is_some()
                {
                    // Settings is closed. The timer owns this question, just as
                    // it owns any save confirmations that Restart Now may open.
                    self.open_question_dialog(
                        MAIN_WINDOW_KEY,
                        QuestionDialogConfig {
                            title: self
                                .ui_state
                                .resolve(localization::Label::RestartQuestionTitle)
                                .to_owned(),
                            description: self
                                .ui_state
                                .resolve(localization::Label::RestartQuestionDescription)
                                .to_owned(),
                            buttons: vec![
                                DialogButtonConfig::new(DialogButtonLabel::Later, None),
                                DialogButtonConfig::new(
                                    DialogButtonLabel::RestartNow,
                                    Some(DialogContinuation::RestartApplication),
                                ),
                            ],
                            default_button: 0,
                            cancel_button: Some(0),
                        },
                    );
                }
            }
            Err(error) => {
                // The applied preferences already set the interface language,
                // so this text follows the language the user just chose.
                let failed = self
                    .ui_state
                    .resolve(localization::Label::SaveSettingsFailedDescription);
                let description = match error {
                    WriteError::RecoveryRequired { path } => format!(
                        "{failed}\n\n{}\n\n{}",
                        self.ui_state
                            .resolve(localization::Label::SettingsRecoveryRequired),
                        path.display()
                    ),
                    WriteError::Io { path, source } => {
                        format!("{failed}\n\n{}: {source}", path.display())
                    }
                };

                self.open_error(
                    SETTINGS_WINDOW_KEY,
                    localization::Label::SaveSettingsFailedTitle,
                    description,
                );
            }
        }
    }
}
