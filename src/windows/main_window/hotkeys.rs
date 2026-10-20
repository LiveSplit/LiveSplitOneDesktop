//! Owns the existing main-window focus/hotkey switching and configuration methods.
//! Timer workflow decisions and native event dispatch stay outside this module.
//! Callers update focus and modifiers on the UI thread; Windows retains its local
//! focused shortcuts/global registration switch through platform/input, while
//! other targets use a no-op focus switch and focused-key lookup.

use crate::hotkey as crate_hotkey;
use livesplit_core::{event::CommandSink, hotkey::Hotkey};
use livesplit_gui::{widgets::WidgetUpdate, winit::event::KeyEvent};

use crate::{
    hotkey::HotkeyDisplayResolver,
    platform::input::{
        apply_global_hotkey_mode, focused_hotkey as platform_focused_hotkey, global_hotkeys_active,
    },
    window_commands::MainWindowCommand,
    windows::main_window::MainWindow,
};

impl MainWindow {
    pub fn set_focus_state(&mut self, focused: bool) {
        // Borrow fields separately: the backend commits focus before this
        // callback performs the existing native registration operation.
        let system = &self._hotkey_system;
        self.hotkey_focus
            .set_focus(focused, |mode| apply_global_hotkey_mode(system, mode));
    }

    fn focused_hotkey(&self, event: &KeyEvent) -> Option<Hotkey> {
        platform_focused_hotkey(
            || global_hotkeys_active(&self._hotkey_system),
            || crate_hotkey::hotkey_from_key_event(event, self.modifiers),
        )
    }

    pub fn handle_focused_timer_hotkey(
        &mut self,
        event: &KeyEvent,
    ) -> WidgetUpdate<MainWindowCommand> {
        let Some(hotkey) = self.focused_hotkey(event) else {
            return WidgetUpdate::none();
        };

        let config = self
            ._hotkey_system
            .lock()
            .expect("hotkey system lock should not be poisoned")
            .config();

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
            return WidgetUpdate::none();
        }

        WidgetUpdate::redraw()
    }

    pub fn apply_hotkey_config(
        &mut self,
        config: livesplit_core::HotkeyConfig,
    ) -> Result<(), String> {
        self._hotkey_system
            .lock()
            .expect("hotkey system lock should not be poisoned")
            .set_config(config)
            .map_err(|error| error.to_string())
    }

    pub fn hotkey_display_resolver(&self) -> HotkeyDisplayResolver {
        HotkeyDisplayResolver::new(self._hotkey_system.clone())
    }
}
