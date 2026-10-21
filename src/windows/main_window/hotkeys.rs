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
    window_commands::MainWindowCommand,
    windows::main_window::MainWindow,
};
use livesplit_core::{HotkeySystem, event::CommandSink, hotkey::Hotkey};
use livesplit_gui::{widgets::Update, winit::event::KeyEvent};
use std::sync::{Arc, Mutex};

impl MainWindow {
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
