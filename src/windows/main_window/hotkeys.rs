//! Owns the existing main-window focus/hotkey switching and configuration methods.
//! Timer workflow decisions and native event dispatch stay outside this module.
//! Callers update focus and modifiers on the UI thread; Windows retains its local
//! focused shortcuts/global registration switch through platform/input, while
//! other targets use a no-op focus switch and focused-key lookup.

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
        self.hotkey_focus.set_focus(focused, |mode| {
            if let Some(system) = system {
                apply_global_hotkey_mode(system, mode);
            }
        });
    }

    fn focused_hotkey(&self, event: &KeyEvent) -> Option<Hotkey> {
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
            drop(self.command_sink.split_or_start());
        } else if config.reset == Some(hotkey) {
            drop(self.command_sink.reset(None));
        } else if config.undo == Some(hotkey) {
            drop(self.command_sink.undo_split());
        } else if config.skip == Some(hotkey) {
            drop(self.command_sink.skip_split());
        } else if config.pause == Some(hotkey) {
            drop(self.command_sink.toggle_pause_or_start());
        } else if config.undo_all_pauses == Some(hotkey) {
            drop(self.command_sink.undo_all_pauses());
        } else if config.previous_comparison == Some(hotkey) {
            drop(self.command_sink.switch_to_previous_comparison());
        } else if config.next_comparison == Some(hotkey) {
            drop(self.command_sink.switch_to_next_comparison());
        } else if config.toggle_timing_method == Some(hotkey) {
            drop(self.command_sink.toggle_timing_method());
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
                .map_err(|error| error.to_string())
        } else {
            // An explicit Settings apply is a useful retry point (unlike every
            // frame or focus event). Failure leaves the timer and Settings open,
            // using the existing owned error dialog without saving bad bindings.
            let system = HotkeySystem::with_config(self.command_sink.clone(), config)
                .map_err(|error| error.to_string())?;
            let system = self.hotkey_system.insert(Arc::new(Mutex::new(system)));
            // Recreating the facility must not manufacture a timer-focus event.
            // In particular, applying from Settings must leave Windows global
            // hooks active when the timer's last observed focus was elsewhere.
            self.hotkey_focus
                .reapply(|mode| apply_global_hotkey_mode(system, mode));
            Ok(())
        }
    }

    pub fn hotkey_display_resolver(&self) -> HotkeyDisplayResolver {
        HotkeyDisplayResolver::new(self.hotkey_system.clone())
    }
}
