//! Exercises startup recovery warnings and injected hotkey failures. Fixtures use
//! in-memory preferences and real timer/dialog content, without loading user
//! files, creating hooks or opening native windows.

use crate::{
    app::{LiveSplitOne, tests::support::bootstrap},
    integrations::auto_splitter_catalog::PreparationGate,
    localization::{Label, SUPPORTED_LANGUAGES, resolve},
    ui::{commands::SettingsWindowCommand, windows::MAIN_WINDOW_KEY},
};
use livesplit_core::{
    Lang, TimerPhase,
    event::{CommandSink, TimerQuery},
    hotkey::{Error, Hotkey, KeyCode, Modifiers, Permission, display::Binding},
};
use livesplit_gui::{
    Application, FontContext, PopupCommandQueue, accesskit::Role, graphics::text::FontMgr,
};
use std::path::PathBuf;

#[test]
fn startup_windows_use_the_platform_window_icon() {
    // A failed hook gives us both the real timer and a dialog definition
    // without registering a global hotkey or creating a native window.
    let app = LiveSplitOne::new(
        bootstrap(Lang::English, None),
        PreparationGate::new(),
        PopupCommandQueue::new().producer(),
        |_, _| Err(Error::AlreadyRegistered),
    );
    let windows = app.windows();
    assert_eq!(windows.len(), 2);
    for window in windows {
        assert_eq!(window.icon.is_none(), cfg!(target_os = "macos"));
    }
}

#[test]
fn config_recovery_warning_is_owned_localized_and_independent_of_hotkey_failure() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let path = PathBuf::from("fixture.config.json");
        let mut commands = None;

        let mut app = LiveSplitOne::new(
            bootstrap(lang, Some(path.clone())),
            PreparationGate::new(),
            PopupCommandQueue::new().producer(),
            |sink, _| {
                commands = Some(sink);
                Err(Error::AlreadyRegistered)
            },
        );

        assert!(app.windows.contains(MAIN_WINDOW_KEY));
        assert_eq!(app.windows().len(), 3);
        assert_eq!(app.windows.dialog_count(), 2);
        let warning = app
            .windows
            .dialog_keys()
            .find(|&key| {
                let dialog = app.windows.get(key).unwrap();
                dialog.definition(None).title == resolve(Label::LoadSettingsFailedTitle, lang)
            })
            .unwrap();
        assert_eq!(
            app.windows.ownership().owner(warning),
            Some(MAIN_WINDOW_KEY)
        );
        let dialog = app.windows.get_mut(warning).unwrap();
        let (tree, _) = dialog
            .accessibility_tree("fixture", &fonts, 500.0, 360.0)
            .unwrap()
            .into_parts();

        let description = format!(
            "{}\n\n{}\n\n{}",
            resolve(Label::LoadSettingsFailedDescription, lang),
            resolve(Label::SettingsRecoveryRequired, lang),
            path.display(),
        );

        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.role() == Role::Label && node.value() == Some(&description))
        );

        app.close_window(warning);
        assert!(app.hotkey_blocker.is_blocked());
        let hotkey_warning = app.windows.dialog_keys().next().unwrap();
        app.close_window(hotkey_warning);
        assert!(!app.hotkey_blocker.is_blocked());
        assert_eq!(app.windows().len(), 1);
        let commands = commands.unwrap();
        drop(commands.split_or_start());
        assert_eq!(commands.get_timer().current_phase(), TimerPhase::Running);
    }
}

#[test]
fn failed_hotkey_initialization_warns_without_preventing_timer_startup() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let mut commands = None;

        let mut app = LiveSplitOne::new(
            bootstrap(lang, None),
            PreparationGate::new(),
            PopupCommandQueue::new().producer(),
            |sink, _| {
                commands = Some(sink);
                Err(Error::AlreadyRegistered)
            },
        );

        // Both windows are enumerated for the normal runtime startup. The
        // warning uses ordinary modal ownership and can be dismissed without
        // closing the timer or losing its command sink.
        assert!(app.windows.contains(MAIN_WINDOW_KEY));
        assert_eq!(app.windows().len(), 2);
        assert_eq!(app.windows.dialog_count(), 1);
        let warning = app.windows.dialog_keys().next().unwrap();
        assert_eq!(
            app.windows.ownership().owner(warning),
            Some(MAIN_WINDOW_KEY)
        );
        assert!(app.hotkey_blocker.is_blocked());
        let dialog = app.windows.get_mut(warning).unwrap();

        assert_eq!(
            dialog.definition(None).title,
            resolve(Label::HotkeysUnavailableTitle, lang),
        );

        let (tree, _) = dialog
            .accessibility_tree("fixture", &fonts, 420.0, 240.0)
            .unwrap()
            .into_parts();

        let description = format!(
            "{}\n\n{}",
            resolve(Label::HotkeysUnavailableDescription, lang),
            Error::AlreadyRegistered,
        );

        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.role() == Role::Label && node.value() == Some(&description))
        );

        app.close_window(warning);
        assert!(app.windows.contains(MAIN_WINDOW_KEY));
        assert!(!app.hotkey_blocker.is_blocked());
        app.on_activation_changed(false);
        app.on_activation_changed(true);
        let main = app.windows.main().unwrap();

        let hotkey = Hotkey {
            key_code: KeyCode::Numpad1,
            modifiers: Modifiers::CONTROL | Modifiers::SHIFT,
        };

        assert_eq!(
            main.hotkey_display_resolver()
                .resolve(hotkey, lang)
                .to_string(),
            Binding::new(hotkey, lang).to_string(),
        );

        let commands = commands.unwrap();
        drop(commands.split_or_start());
        assert_eq!(commands.get_timer().current_phase(), TimerPhase::Running);
    }
}

#[test]
fn missing_permission_keeps_startup_running_with_fully_localized_guidance() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        for (permission, label) in [
            (
                Permission::InputMonitoring,
                Label::HotkeyInputMonitoringRequired,
            ),
            (
                Permission::Accessibility,
                Label::HotkeyAccessibilityRequired,
            ),
        ] {
            let mut app = LiveSplitOne::new(
                bootstrap(lang, None),
                PreparationGate::new(),
                PopupCommandQueue::new().producer(),
                |_, _| Err(Error::PermissionRequired(permission)),
            );

            assert!(app.windows.main().is_some());
            assert_eq!(app.windows.dialog_count(), 1);
            let key = app.windows.dialog_keys().next().unwrap();
            let dialog = app.windows.get_mut(key).unwrap();
            let (tree, _) = dialog
                .accessibility_tree("fixture", &fonts, 520.0, 400.0)
                .unwrap()
                .into_parts();

            assert!(tree.nodes.iter().any(|(_, node)| node.role() == Role::Label
                && node.value() == Some(resolve(label, lang))));

            assert!(
                !tree
                    .nodes
                    .iter()
                    .any(|(_, node)| node.value().or_else(|| node.label())
                        == Some(Error::PermissionRequired(permission).to_string().as_str()))
            );
            app.close_window(key);
            assert!(app.windows.contains(MAIN_WINDOW_KEY));
            assert!(!app.hotkey_blocker.is_blocked());
            app.handle_settings_command(SettingsWindowCommand::RequestHotkeyAccess);
            assert!(!app.windows.has_dialogs());
        }
    }
}
