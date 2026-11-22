//! Owns the existing main-window focus/hotkey switching and configuration methods.
//! Timer workflow decisions and native event dispatch stay outside this module.
//! Callers report application activation on the UI thread. Windows switches
//! between global and local shortcuts when foreground ownership changes. Linux and macOS can use local bindings when
//! global hooks are unavailable, without changing registrations on focus.
//! Auxiliary windows suspend both registration and local dispatch independently
//! of commands supplied by auto splitters or explicit controls.

use crate::{
    localization::Label,
    platform::{
        hotkey_access,
        input::{self, apply_global_hotkey_mode, global_hotkeys_active},
    },
    storage::config::Config,
    timer::{
        commands::MainWindowCommandSink,
        hotkeys::{self as hotkey, HotkeyDisplayResolver},
    },
    ui::{commands::MainWindowCommand, windows::main_window::MainWindow},
};
use livesplit_core::{
    HotkeyConfig, HotkeySystem,
    event::CommandSink,
    hotkey::{Hotkey, Result as HotkeyResult},
};
use livesplit_gui::{diagnostics, input::KeyEvent, widgets::Update};
use std::sync::{Arc, Mutex};

impl MainWindow {
    pub fn set_application_active(&mut self, active: bool) {
        // Keep tracking activation while the hook is suspended or unavailable.
        // Closing an editor or retrying registration uses this same state.
        let system = &self.hotkey_system;
        let suspended = self.hotkey_blocker.is_blocked();
        self.hotkey_focus.set_application_active(active, |mode| {
            if let Some(system) = system {
                apply_global_hotkey_mode(system, mode.unless_suspended(suspended));
            }
        });
    }

    /// Match auxiliary-window/topmost suspension. Registration is changed only
    /// on transitions, while the producer gate also catches in-flight callbacks
    /// if unregistering fails or a callback was queued before suspension.
    pub fn set_hotkeys_suspended(&mut self, suspended: bool) {
        if self.hotkey_blocker.is_blocked() == suspended {
            return;
        }

        self.hotkey_blocker.set_blocked(suspended);
        self.refresh_hotkey_registration();
    }

    fn refresh_hotkey_registration(&self) {
        if let Some(system) = &self.hotkey_system {
            apply_global_hotkey_mode(
                system,
                self.hotkey_focus
                    .global_mode()
                    .unless_suspended(self.hotkey_blocker.is_blocked()),
            );
        }
    }

    fn focused_hotkey(&self, event: &KeyEvent) -> Option<Hotkey> {
        // Auxiliary-window suspension must disable focused shortcuts too, including
        // when the timer regains focus while an editor is still open.
        if self.hotkey_blocker.is_blocked() {
            return None;
        }

        input::focused_hotkey(
            self.hotkey_system
                .as_ref()
                .map(|system| || global_hotkeys_active(system)),
            || hotkey::hotkey_from_key_event(event, self.modifiers),
        )
    }

    pub fn handle_focused_timer_hotkey(&mut self, event: &KeyEvent) -> Update<MainWindowCommand> {
        let Some(hotkey) = self.focused_hotkey(event) else {
            return Update::none();
        };

        // With no native hook, the saved configuration is the binding source.
        // A backend that suspends a working hook can read its live bindings.
        let config = self.hotkey_system.as_ref().map_or_else(
            || self.config.read(Config::hotkeys),
            |system| {
                system
                    .lock()
                    .expect("hotkey system lock should not be poisoned")
                    .config()
            },
        );

        if config.split == Some(hotkey) {
            drop(self.hotkey_sink.split_or_start());
        } else if config.reset == Some(hotkey) {
            drop(self.hotkey_sink.reset(None));
        } else if config.undo == Some(hotkey) {
            drop(self.hotkey_sink.undo_split());
        } else if config.skip == Some(hotkey) {
            drop(self.hotkey_sink.skip_split());
        } else if config.pause == Some(hotkey) {
            drop(self.hotkey_sink.toggle_pause_or_start());
        } else if config.undo_all_pauses == Some(hotkey) {
            drop(self.hotkey_sink.undo_all_pauses());
        } else if config.previous_comparison == Some(hotkey) {
            drop(self.hotkey_sink.switch_to_previous_comparison());
        } else if config.next_comparison == Some(hotkey) {
            drop(self.hotkey_sink.switch_to_next_comparison());
        } else if config.toggle_timing_method == Some(hotkey) {
            drop(self.hotkey_sink.toggle_timing_method());
        } else {
            return Update::none();
        }

        Update::redraw()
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
        if let Some(system) = &self.hotkey_system {
            system
                .lock()
                .expect("hotkey system lock should not be poisoned")
                .set_config(config)
                .map_err(|error| error.to_string())?;
        } else {
            // Retry only on an explicit Settings apply, never on a frame or focus
            // event. Startup already explained that global hotkeys are unavailable:
            // another permission/backend failure must not prevent saving unrelated
            // preferences or bindings for a future session. A working system's
            // rejected binding above still reports an actionable apply failure.
            match initialize(self.hotkey_sink.clone(), config) {
                Ok(system) => self.hotkey_system = Some(Arc::new(Mutex::new(system))),
                Err(error) => diagnostics::report(format_args!(
                    "Global hotkeys remain unavailable after Settings apply: {error}"
                )),
            }
        }

        // Configuration changes and retries must preserve suspension while
        // Settings remains open. Closing it restores the recorded focus policy.
        self.refresh_hotkey_registration();
        Ok(())
    }

    /// Opening Settings is an explicit observation boundary, never a frame query.
    pub fn hotkey_permission_help(&self) -> Option<Label> {
        if self.hotkey_system.is_some() {
            None
        } else {
            hotkey_access::settings_help()
        }
    }

    /// Request access from an explicit Settings action, then retry saved bindings.
    /// Missing grants remain diagnostic-only; the editor keeps its drafts.
    pub fn request_hotkey_access(&mut self) {
        self.request_hotkey_access_with(hotkey_access::request, HotkeySystem::with_config);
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
        if self.hotkey_system.is_some() {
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
        HotkeyDisplayResolver::new(self.hotkey_system.clone())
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
                main_window::{MainWindow, MainWindowLanguageInputs},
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
        let active_in_app = !cfg!(target_os = "windows");

        for escape_returns_to_owner in [true, false] {
            main.set_application_active(true);
            main.handle_event(Event::WindowFocused(true));
            main.capture_context_menu_item(Command::Settings);
            main.handle_event(Event::WindowFocused(false));
            assert_eq!(main.hotkey_focus.global_mode().is_active(), active_in_app);

            // Escape may restore focus to the timer. Switching directly from
            // the menu has no further timer focus event at all.
            if escape_returns_to_owner {
                main.handle_event(Event::WindowFocused(true));
                main.handle_event(Event::WindowFocused(false));
            }

            main.set_application_active(false);
            assert!(main.hotkey_focus.global_mode().is_active());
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
            assert!(main.hotkey_system.is_none());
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

        assert!(main.hotkey_system.is_none());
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
        assert!(main.hotkey_system.is_none());
        assert!(main.hotkey_blocker.is_blocked());
        assert_eq!(main.config.read(Config::hotkeys).split, saved.split);
    }
}
