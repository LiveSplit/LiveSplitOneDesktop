//! Connects timer window events and Settings actions to keyboard routing.
//! Native activation and hook ownership stay in the platform facility; modal
//! suspension applies only to the keyboard producer's timer command handle.

use crate::{
    localization::Label,
    platform::hotkeys,
    storage::config::Config,
    timer::{
        commands::MainWindowCommandSink,
        hotkeys::{self as hotkey, HotkeyDisplayResolver},
    },
    ui::{commands::MainWindowCommand, windows::main::MainWindow},
};
use livesplit_core::{HotkeyConfig, HotkeySystem, hotkey::Result as HotkeyResult};
use livesplit_gui::{diagnostics, input::KeyEvent, widgets::Update};

impl MainWindow {
    pub fn set_application_active(&mut self, active: bool) {
        self.hotkeys
            .set_application_active(active, self.hotkey_blocker.is_blocked());
    }

    /// Match auxiliary-window/topmost suspension. Registration is changed only
    /// on transitions, while the producer gate also catches in-flight callbacks
    /// if unregistering fails or a callback was queued before suspension.
    pub fn set_hotkeys_suspended(&mut self, suspended: bool) {
        if self.hotkey_blocker.is_blocked() == suspended {
            return;
        }

        self.hotkey_blocker.set_blocked(suspended);
        self.hotkeys.sync_registration(suspended);
    }

    pub fn handle_focused_timer_hotkey(&mut self, event: &KeyEvent) -> Update<MainWindowCommand> {
        if !self
            .hotkeys
            .accepts_focused_key(self.hotkey_blocker.is_blocked())
        {
            return Update::none();
        }
        let Some(key) = hotkey::hotkey_from_key_event(event, self.modifiers) else {
            return Update::none();
        };
        let config = self.hotkeys.bindings(|| self.config.read(Config::hotkeys));
        Update::redraw_if(hotkey::dispatch_binding(config, key, &self.hotkey_sink))
    }

    pub fn apply_hotkey_config(&mut self, config: HotkeyConfig) -> Result<(), String> {
        self.apply_hotkey_config_with(config, HotkeySystem::with_config)
    }

    /// Supply initialization explicitly so unavailable native hooks can be tested
    /// without creating registrations or depending on desktop permissions.
    fn apply_hotkey_config_with(
        &mut self,
        config: HotkeyConfig,
        initialize: impl FnOnce(
            MainWindowCommandSink,
            HotkeyConfig,
        ) -> HotkeyResult<HotkeySystem<MainWindowCommandSink>>,
    ) -> Result<(), String> {
        self.hotkeys
            .configure(config, self.hotkey_blocker.is_blocked(), |bindings| {
                initialize(self.hotkey_sink.clone(), bindings)
            })
            .map_err(|error| error.to_string())
    }

    /// Opening Settings is an explicit observation boundary, never a frame query.
    pub fn hotkey_permission_help(&self) -> Option<Label> {
        if self.hotkeys.has_hook() {
            None
        } else {
            hotkeys::settings_help()
        }
    }

    /// Request access from an explicit Settings action, then retry saved bindings.
    /// Missing grants remain diagnostic-only; the editor keeps its drafts.
    pub fn request_hotkey_access(&mut self) {
        self.request_hotkey_access_with(hotkeys::request, HotkeySystem::with_config);
    }

    /// The OS prompt runs without holding the hook mutex. Keep saved bindings
    /// separate from Settings drafts, and retain ordinary editor suspension.
    fn request_hotkey_access_with(
        &mut self,
        request: impl FnOnce() -> HotkeyResult<()>,
        initialize: impl FnOnce(
            MainWindowCommandSink,
            HotkeyConfig,
        ) -> HotkeyResult<HotkeySystem<MainWindowCommandSink>>,
    ) {
        if self.hotkeys.has_hook() {
            return;
        }

        if let Err(error) = request() {
            diagnostics::report(format_args!(
                "Global hotkey permission request did not grant access: {error}"
            ));
            return;
        }

        let config = self.config.read(Config::hotkeys);

        // There is no working hook to reconfigure, so this path can only fail
        // initialization, already diagnosed by the ordinary retry policy.
        if let Err(error) = self.apply_hotkey_config_with(config, initialize) {
            diagnostics::report(format_args!("Cannot retry global hotkeys: {error}"));
        }
    }

    pub fn hotkey_display_resolver(&self) -> HotkeyDisplayResolver {
        HotkeyDisplayResolver::new(self.hotkeys.display_hook())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        integrations::auto_splitter_catalog::PreparationGate,
        layout::shared::SharedLayout,
        localization::{AutomaticLanguage, LiveLanguage},
        storage::{
            config::{Config, SharedConfig},
            documents::default_run,
        },
        timer::commands::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
        ui::{
            menu::model::Command,
            windows::{
                WindowWidget,
                main::{MainWindow, MainWindowLanguageInputs},
            },
        },
    };

    use livesplit_core::{
        HotkeyConfig, Lang, Layout, Timer,
        hotkey::{Error, Hotkey, KeyCode, Permission},
    };

    use livesplit_gui::{PopupCommandQueue, widgets::Event};

    use std::cell::Cell;

    #[track_caller]
    fn main_without_hooks(config: SharedConfig) -> MainWindow {
        let (main, startup_error) = MainWindow::new(
            SharedLayout::new(Layout::default(), config.read(Config::main_window_size)),
            Timer::new(default_run(Lang::English)).unwrap(),
            config,
            MainWindowCommandBlocker::default(),
            PendingMainWindowCommandQueue::default(),
            PreparationGate::new(),
            MainWindowLanguageInputs {
                live: LiveLanguage::new(Lang::English).reader(),
                automatic: AutomaticLanguage::new(|| Lang::English),
            },
            &PopupCommandQueue::new().producer(),
            |_, _| Err(Error::AlreadyRegistered),
        );

        assert!(startup_error.is_some());
        main
    }

    #[test]
    fn switching_to_the_game_restores_hotkeys_without_a_menu_result() {
        let mut main = main_without_hooks(SharedConfig::default());

        for escape_returns_to_owner in [true, false] {
            main.set_application_active(true);
            main.handle_event(Event::WindowFocused(true));
            main.capture_context_menu_item(Command::Settings);
            main.handle_event(Event::WindowFocused(false));
            assert!(!main.hotkeys.wants_global_registration(false));

            // Escape may restore focus to the timer. Switching directly from
            // the menu has no further timer focus event at all.
            if escape_returns_to_owner {
                main.handle_event(Event::WindowFocused(true));
                main.handle_event(Event::WindowFocused(false));
            }

            main.set_application_active(false);
            assert!(main.hotkeys.wants_global_registration(false));
        }
    }

    #[test]
    fn unavailable_hotkeys_allow_settings_apply_and_retry_with_the_latest_bindings() {
        let mut main = main_without_hooks(SharedConfig::default());
        main.set_hotkeys_suspended(true);
        let mut attempts = 0;

        // Each explicit apply retries initialization with the edited bindings.
        // The caller must still get success so Settings can persist them and
        // unrelated preferences even when no native hook can be constructed.
        for key_code in [KeyCode::Numpad1, KeyCode::Numpad2] {
            let hotkey = Hotkey::from(key_code);

            let config = HotkeyConfig {
                split: Some(hotkey),
                ..HotkeyConfig::default()
            };

            let result = main.apply_hotkey_config_with(config, |_, received| {
                attempts += 1;
                assert_eq!(received.split, Some(hotkey));
                Err(Error::AlreadyRegistered)
            });

            assert!(result.is_ok());
            assert!(!main.hotkeys.has_hook());
            assert!(main.hotkey_blocker.is_blocked());
        }

        assert_eq!(attempts, 2);
        main.set_hotkeys_suspended(false);
        assert!(!main.hotkey_blocker.is_blocked());
    }

    #[test]
    fn explicit_permission_requests_preserve_suspension_and_saved_bindings() {
        let mut main = main_without_hooks(SharedConfig::default());
        main.set_hotkeys_suspended(true);

        main.request_hotkey_access_with(
            || Err(Error::PermissionRequired(Permission::InputMonitoring)),
            |_, _| panic!("denied permission must not create a native hook"),
        );

        assert!(!main.hotkeys.has_hook());
        assert!(main.hotkey_blocker.is_blocked());
        let saved = main.config.read(Config::hotkeys);
        let attempts = Cell::new(0);

        main.request_hotkey_access_with(
            || Ok(()),
            |_, config| {
                attempts.set(attempts.get() + 1);
                assert_eq!(config.split, saved.split);
                Err(Error::AlreadyRegistered)
            },
        );

        assert_eq!(attempts.get(), 1);
        assert!(!main.hotkeys.has_hook());
        assert!(main.hotkey_blocker.is_blocked());
        assert_eq!(main.config.read(Config::hotkeys).split, saved.split);
    }
}
