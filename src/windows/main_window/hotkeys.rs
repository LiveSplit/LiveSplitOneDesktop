//! Owns the existing main-window focus/hotkey switching and configuration methods.
//! Timer workflow decisions and native event dispatch stay outside this module.
//! Callers update focus and modifiers on the UI thread; Windows retains its local
//! focused shortcuts/global registration switch through platform/input, while
//! other targets use a no-op focus switch and focused-key lookup. Auxiliary
//! windows suspend both registration and local dispatch, independently of commands
//! supplied by auto splitters or explicit controls.

use crate::{
    config::Config,
    hotkey::{self, HotkeyDisplayResolver},
    platform::input::{self, apply_global_hotkey_mode, global_hotkeys_active},
    timer_command_sink::MainWindowCommandBlocker,
    window_commands::MainWindowCommand,
    windows::main_window::MainWindow,
};
use livesplit_core::{HotkeySystem, event::CommandSink, hotkey::Hotkey};
use livesplit_gui::{widgets::Update, winit::event::KeyEvent};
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
        // Inactive global hooks normally enable the Windows local fallback.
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
        // unavailable. The saved bindings remain usable by Windows' local path;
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

    pub fn apply_hotkey_config(
        &mut self,
        config: livesplit_core::HotkeyConfig,
    ) -> Result<(), String> {
        if let Some(system) = &self.hotkey_system {
            system
                .lock()
                .expect("hotkey system lock should not be poisoned")
                .set_config(config)
                .map_err(|error| error.to_string())?;
        } else {
            // An explicit Settings apply is a useful retry point (unlike every
            // frame or focus event). Failure leaves the timer and Settings open,
            // using the existing owned error dialog without saving bad bindings.
            let system = HotkeySystem::with_config(self.hotkey_sink.clone(), config)
                .map_err(|error| error.to_string())?;
            self.hotkey_system = Some(Arc::new(Mutex::new(system)));
        }

        // Configuration changes and retries must preserve suspension while
        // Settings remains open. Closing it restores the recorded focus policy.
        self.refresh_hotkey_registration();
        Ok(())
    }

    pub fn hotkey_display_resolver(&self) -> HotkeyDisplayResolver {
        HotkeyDisplayResolver::new(self.hotkey_system.clone())
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        timer_command_sink::MainWindowCommandBlocker,
        windows::main_window::hotkeys::with_suspended_hotkeys,
    };
    use std::{
        cell::Cell,
        panic::{AssertUnwindSafe, catch_unwind},
    };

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
