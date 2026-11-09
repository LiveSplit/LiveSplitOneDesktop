//! Exercises startup recovery warnings and injected hotkey failures. Fixtures use
//! in-memory preferences and real timer/dialog content, without loading user
//! files, creating hooks or opening native windows.

use crate::{
    app::{AppBootstrap, AppUiState, LiveSplitOne},
    auto_splitter_catalog::PreparationGate,
    config::{Config, SharedConfig, default_run},
    localization::{AutomaticLanguage, Label, SUPPORTED_LANGUAGES, resolve},
    shared_layout::SharedLayout,
    timer_command_sink::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
    window_commands::SettingsWindowCommand,
    windows::MAIN_WINDOW_KEY,
};
use livesplit_core::{
    Lang, Layout, Timer, TimerPhase,
    event::{CommandSink, TimerQuery},
    hotkey::{Error, Hotkey, KeyCode, Modifiers, Permission, display::Binding},
};
use livesplit_gui::{Application, FontContext, PopupCommandQueue, graphics::text::FontMgr};
use std::path::PathBuf;

#[track_caller]
pub fn bootstrap(lang: Lang, config_recovery_path: Option<PathBuf>) -> AppBootstrap {
    let config = SharedConfig::default();
    let ui_state =
        config.read(|config| AppUiState::from_config(config, AutomaticLanguage::new(move || lang)));
    AppBootstrap {
        shared_layout: SharedLayout::new(
            Layout::default_layout(lang),
            config.read(Config::main_window_size),
        ),
        config,
        config_recovery_path,
        ui_state,
        timer: Timer::new(default_run(lang)).unwrap(),
        hotkey_blocker: MainWindowCommandBlocker::default(),
        pending_main_window_commands: PendingMainWindowCommandQueue::default(),
    }
}

#[test]
fn config_recovery_warning_is_owned_localized_and_independent_of_hotkey_failure() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let path = PathBuf::from("fixture.config.yml");
        let mut commands = None;

        let mut app = LiveSplitOne::new(
            bootstrap(lang, Some(path.clone())),
            PreparationGate::new(),
            PopupCommandQueue::new().producer(),
            |_, sink| {
                commands = Some(sink);
                Err(Error::AlreadyRegistered)
            },
        );

        assert!(app.has_window(MAIN_WINDOW_KEY));
        assert_eq!(app.windows().len(), 3);
        assert_eq!(app.dialogs.len(), 2);
        let (&warning, dialog) = app
            .dialogs
            .iter_mut()
            .find(|(_, dialog)| {
                dialog.definition(None).attributes.title
                    == resolve(Label::LoadSettingsFailedTitle, lang)
            })
            .unwrap();
        assert_eq!(app.window_owner[&warning], MAIN_WINDOW_KEY);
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
                .any(|(_, node)| node.label() == Some(&description))
        );

        app.close_window(warning);
        assert!(app.hotkey_blocker.is_blocked());
        let hotkey_warning = *app.dialogs.keys().next().unwrap();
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
            |_, sink| {
                commands = Some(sink);
                Err(Error::AlreadyRegistered)
            },
        );

        // Both windows are enumerated for the normal runtime startup. The
        // warning uses ordinary modal ownership and can be dismissed without
        // closing the timer or losing its command sink.
        assert!(app.has_window(MAIN_WINDOW_KEY));
        assert_eq!(app.windows().len(), 2);
        assert_eq!(app.dialogs.len(), 1);
        let warning = *app.dialogs.keys().next().unwrap();
        assert_eq!(app.window_owner[&warning], MAIN_WINDOW_KEY);
        assert!(app.hotkey_blocker.is_blocked());
        let dialog = app.dialogs.get_mut(&warning).unwrap();

        assert_eq!(
            dialog.definition(None).attributes.title,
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
                .any(|(_, node)| node.label() == Some(&description))
        );

        app.close_window(warning);
        assert!(app.has_window(MAIN_WINDOW_KEY));
        assert!(!app.hotkey_blocker.is_blocked());
        let main = app.main_window.as_mut().unwrap();
        main.set_focus_state(false);
        main.set_focus_state(true);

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

            assert!(app.main_window.is_some());
            assert_eq!(app.dialogs.len(), 1);
            let (&key, dialog) = app.dialogs.iter_mut().next().unwrap();
            let (tree, _) = dialog
                .accessibility_tree("fixture", &fonts, 520.0, 400.0)
                .unwrap()
                .into_parts();

            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(resolve(label, lang)))
            );

            assert!(!tree.nodes.iter().any(|(_, node)| node.label()
                == Some(Error::PermissionRequired(permission).to_string().as_str())));
            app.close_window(key);
            assert!(app.has_window(MAIN_WINDOW_KEY));
            assert!(!app.hotkey_blocker.is_blocked());
            app.handle_settings_command(SettingsWindowCommand::RequestHotkeyAccess);
            assert!(app.dialogs.is_empty());
        }
    }
}
