//! Owns the existing main-window focus/hotkey switching and configuration methods.
//! Timer workflow decisions and native event dispatch stay outside this module.
//! Callers update focus and modifiers on the UI thread. Windows switches between
//! global and focused shortcuts; macOS falls back locally when global hooks are
//! unavailable without changing registrations on focus. Other targets retain
//! their existing input policy. Auxiliary
//! windows suspend both registration and local dispatch, independently of commands
//! supplied by auto splitters or explicit controls.

use crate::{
    config::Config,
    hotkey::{self, HotkeyDisplayResolver},
    localization::Label,
    platform::{
        hotkey_access,
        input::{self, apply_global_hotkey_mode, global_hotkeys_active},
    },
    timer_command_sink::{MainWindowCommandBlocker, MainWindowCommandSink},
    window_commands::MainWindowCommand,
    windows::main_window::MainWindow,
};
use livesplit_core::{
    HotkeyConfig, HotkeySystem,
    event::CommandSink,
    hotkey::{Hotkey, Result as HotkeyResult},
};
use livesplit_gui::{diagnostics, input::KeyEvent, widgets::Update};
use std::sync::{Arc, Mutex};

/// A native file picker runs a nested OS loop outside the application's window
/// registry. Keep both native registrations and the hotkey producer suspended
/// until that loop returns, without holding the hotkey mutex across OS callbacks.
/// Restoring the previous state also preserves an existing editor's suspension.
struct HotkeySuspension<'a, F: FnMut(bool)> {
    blocker: &'a MainWindowCommandBlocker,
    previous: bool,
    registration: F,
}

impl<F: FnMut(bool)> Drop for HotkeySuspension<'_, F> {
    fn drop(&mut self) {
        self.blocker.set_blocked(self.previous);
        (self.registration)(self.previous);
    }
}

fn with_suspended_hotkeys<T>(
    blocker: &MainWindowCommandBlocker,
    registration: impl FnMut(bool),
    show: impl FnOnce() -> T,
) -> T {
    let mut suspension = HotkeySuspension {
        blocker,
        previous: blocker.is_blocked(),
        registration,
    };

    blocker.set_blocked(true);
    (suspension.registration)(true);

    show()
}

impl MainWindow {
    /// Native pickers do not enter the logical window registry. Scope their
    /// hotkey suspension explicitly; auto-splitter commands retain their own
    /// independent admission policy while the UI thread waits for the picker.
    pub fn with_native_file_dialog<T>(&self, show: impl FnOnce() -> T) -> T {
        // The dialog blocks until it closes, so an always-on-top timer must be
        // lowered around it directly: the window definition's suspension
        // would only apply afterwards. Before the native window exists there
        // is nothing to lower.
        let show = || match &self.modal_host {
            Some(host) => host.run(show),
            None => show(),
        };

        with_suspended_hotkeys(
            &self.hotkey_blocker,
            |suspended| {
                if let Some(system) = &self.hotkey_system {
                    apply_global_hotkey_mode(
                        system,
                        self.hotkey_focus.global_mode().unless_suspended(suspended),
                    );
                }
            },
            show,
        )
    }

    pub fn set_focus_state(&mut self, focused: bool) {
        // Borrow fields separately: the backend commits focus before this
        // callback performs the existing native registration operation.
        let system = &self.hotkey_system;
        let suspended = self.hotkey_blocker.is_blocked();
        self.hotkey_focus.set_focus(focused, |mode| {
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
        // Inactive global hooks enable the Windows/macOS local fallback.
        // Auxiliary-window suspension must disable that fallback too, including
        // when the timer regains focus while an editor is still open.
        if self.hotkey_blocker.is_blocked() {
            return None;
        }

        input::focused_hotkey(
            || {
                self.hotkey_system
                    .as_ref()
                    .is_some_and(|system| global_hotkeys_active(system))
            },
            || hotkey::hotkey_from_key_event(event, self.modifiers),
        )
    }

    pub fn handle_focused_timer_hotkey(&mut self, event: &KeyEvent) -> Update<MainWindowCommand> {
        let Some(hotkey) = self.focused_hotkey(event) else {
            return Update::none();
        };

        // Preserve the backend's focused-key policy when global hooks are
        // unavailable. Saved bindings remain usable locally on Windows/macOS;
        // other platforms keep their existing input behavior.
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
        auto_splitter_catalog::PreparationGate,
        config::{Config, SharedConfig, default_run},
        localization::{AutomaticLanguage, LiveLanguage},
        shared_layout::SharedLayout,
        timer_command_sink::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
        windows::main_window::{
            MainWindow, MainWindowLanguageInputs, hotkeys::with_suspended_hotkeys,
        },
    };

    use livesplit_core::{
        HotkeyConfig, Lang, Layout, Timer,
        hotkey::{Error, Hotkey, KeyCode, Permission},
    };

    use livesplit_gui::PopupCommandQueue;

    use std::{
        cell::Cell,
        panic::{AssertUnwindSafe, catch_unwind},
    };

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

    #[test]
    fn native_picker_suspends_registration_and_restores_prior_policy() {
        // The backend's normal mode can be active (portable/unfocused Windows)
        // or inactive (focused Windows). An editor may already have suspended it.
        for normally_active in [false, true] {
            for previously_suspended in [false, true] {
                let blocker = MainWindowCommandBlocker::default();
                blocker.set_blocked(previously_suspended);
                let active = Cell::new(normally_active && !previously_suspended);

                // Cancellation, selection and an error all return through the
                // same scope; no early return can leave hooks disabled.
                for outcome in [Ok(None), Ok(Some("fixture")), Err("picker failure")] {
                    let result = with_suspended_hotkeys(
                        &blocker,
                        |suspended| active.set(normally_active && !suspended),
                        || {
                            assert!(blocker.is_blocked());
                            assert!(!active.get());
                            outcome
                        },
                    );

                    assert_eq!(result, outcome);
                    assert_eq!(blocker.is_blocked(), previously_suspended);
                    assert_eq!(active.get(), normally_active && !previously_suspended);
                }
            }
        }
    }

    #[test]
    fn native_picker_unwind_restores_existing_suspension() {
        for previous in [false, true] {
            let blocker = MainWindowCommandBlocker::default();
            blocker.set_blocked(previous);
            let suspended = Cell::new(previous);
            let result = catch_unwind(AssertUnwindSafe(|| {
                with_suspended_hotkeys(
                    &blocker,
                    |value| suspended.set(value),
                    || {
                        assert!(blocker.is_blocked());
                        assert!(suspended.get());
                        panic!("fixture picker panic");
                    },
                );
            }));

            assert!(result.is_err());
            assert_eq!(blocker.is_blocked(), previous);
            assert_eq!(suspended.get(), previous);
        }
    }
}
