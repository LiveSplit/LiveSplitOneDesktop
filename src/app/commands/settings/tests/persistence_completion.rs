//! Settings persistence completion through real owned dialog and close routing.
//!
//! Storage failures are supplied as operation results; no user files, native
//! hotkeys or windows are created. Session preferences have already been applied,
//! matching the completion method's contract and keeping Cancel semantics explicit.

use crate::{
    app::tests::support::windowless::application,
    localization::{Label, SUPPORTED_LANGUAGES, get_locale_opt, locale, resolve},
    storage::config::{Config, WriteError, appearance::ThemePreference},
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand},
        windows::SETTINGS_WINDOW_KEY,
    },
};
use livesplit_core::Lang;
use livesplit_gui::{FontContext, accesskit::Role, graphics::text::FontMgr};
use std::{io, path::Path};

const PATH: &str = "fixture.config.json";

/// Each write failure, with the details its dialog shows in `lang` after the
/// common description. The path appears exactly once.
fn failures(lang: Lang) -> [(fn() -> WriteError, String); 2] {
    [
        (
            || WriteError::Io {
                path: PATH.into(),
                source: io::Error::other("診断"),
            },
            format!("{}: 診断", Path::new(PATH).display()),
        ),
        (
            || WriteError::RecoveryRequired { path: PATH.into() },
            format!(
                "{}\n\n{}",
                resolve(Label::SettingsRecoveryRequired, lang),
                Path::new(PATH).display()
            ),
        ),
    ]
}

#[test]
fn failed_settings_save_owns_a_localized_error_and_keeps_settings_for_retry() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        for (failure, details) in failures(lang) {
            let config: Config = Config::with_ui_preferences(Some(lang), ThemePreference::Light);
            let mut app = application(config);
            app.handle_main_window_command(MainWindowCommand::OpenWindow(
                AuxiliaryWindow::Settings,
            ));
            app.finish_settings_save(Err(failure()));

            assert!(app.windows.contains(SETTINGS_WINDOW_KEY));
            assert_eq!(app.windows.dialog_count(), 1);
            let dialog_key = app.windows.dialog_keys().next().unwrap();
            assert_eq!(
                app.windows.ownership().owner(dialog_key),
                Some(SETTINGS_WINDOW_KEY)
            );
            let dialog = app.windows.get_mut(dialog_key).unwrap();

            assert_eq!(
                dialog.definition(None).title,
                resolve(Label::SaveSettingsFailedTitle, lang)
            );

            let (tree, _) = dialog
                .accessibility_tree("fixture", &fonts, 460.0, 260.0)
                .unwrap()
                .into_parts();

            let description = format!(
                "{}\n\n{details}",
                resolve(Label::SaveSettingsFailedDescription, lang)
            );

            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.role() == Role::Label
                        && node.value() == Some(&description))
            );

            app.close_window(dialog_key);
            assert!(app.windows.contains(SETTINGS_WINDOW_KEY));
            app.finish_settings_save(Ok(app.config.read(Config::hardware_acceleration)));
            assert!(!app.windows.contains(SETTINGS_WINDOW_KEY));
            assert!(!app.windows.has_dialogs() && app.windows.ownership().is_empty());

            assert_eq!(
                get_locale_opt(app.config.read(Config::selected_language)),
                Some(locale(lang))
            );

            assert_eq!(
                app.config.read(Config::selected_theme),
                ThemePreference::Light
            );

            // Cancelling after an applied-but-unsaved change also retains the
            // session values and removes its owned error instead of replaying it.
            app.handle_main_window_command(MainWindowCommand::OpenWindow(
                AuxiliaryWindow::Settings,
            ));
            app.finish_settings_save(Err(failure()));
            app.close_window(SETTINGS_WINDOW_KEY);
            assert!(!app.windows.has_dialogs() && app.windows.ownership().is_empty());

            assert_eq!(
                get_locale_opt(app.config.read(Config::selected_language)),
                Some(locale(lang))
            );

            assert_eq!(
                app.config.read(Config::selected_theme),
                ThemePreference::Light
            );
        }
    }
}
