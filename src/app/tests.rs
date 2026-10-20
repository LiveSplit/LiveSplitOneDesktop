//! Exercises startup composition with injected hotkey failures. Fixtures use
//! in-memory preferences and real timer/dialog content, without loading user
//! files, creating hooks or opening native windows.

use crate::{
    app::{AppBootstrap, AppUiState, LiveSplitOne},
    auto_splitter_catalog::PreparationGate,
    config::{Config, SharedConfig, default_run},
    localization::{AutomaticLanguage, Label, SUPPORTED_LANGUAGES, resolve},
    shared_layout::SharedLayout,
    timer_command_sink::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
    windows::MAIN_WINDOW_KEY,
};
use livesplit_core::{
    Layout, Timer, TimerPhase,
    event::{CommandSink, TimerQuery},
    hotkey::{Error, Hotkey, KeyCode, Modifiers},
};
use livesplit_gui::{Application, FontContext, PopupCommandQueue, skia_safe::FontMgr};

#[test]
fn failed_hotkey_initialization_warns_without_preventing_timer_startup() {
    let fonts = FontContext::new(FontMgr::new());

    for &lang in SUPPORTED_LANGUAGES {
        let config = SharedConfig::default();
        let ui_state = config
            .read(|config| AppUiState::from_config(config, AutomaticLanguage::new(move || lang)));
        let bootstrap = AppBootstrap {
            shared_layout: SharedLayout::new(
                Layout::default_layout(lang),
                config.read(Config::main_window_size),
            ),
            config,
            ui_state,
            timer: Timer::new(default_run(lang)).unwrap(),
            main_window_command_blocker: MainWindowCommandBlocker::default(),
            pending_main_window_commands: PendingMainWindowCommandQueue::default(),
        };
        let mut commands = None;
        let mut app = LiveSplitOne::new(
            bootstrap,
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
        assert!(app.main_window_command_blocker.is_blocked());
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
        assert!(!app.main_window_command_blocker.is_blocked());
        let main = app.main_window.as_mut().unwrap();
        main.set_focus_state(false);
        main.set_focus_state(true);
        assert_eq!(
            main.hotkey_display_resolver().resolve(Hotkey {
                key_code: KeyCode::KeyA,
                modifiers: Modifiers::empty(),
            }),
            KeyCode::KeyA.name(),
        );
        let commands = commands.unwrap();
        drop(commands.split_or_start());
        assert_eq!(commands.get_timer().current_phase(), TimerPhase::Running);
    }
}
