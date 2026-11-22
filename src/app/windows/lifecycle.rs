//! Owns existing window lookup, logical ownership, close/teardown and widget dispatch.
//! Command/workflow decisions and native framework callbacks remain elsewhere.
//! UI-thread calls preserve recursion/removal order, idempotent close acknowledgment, modal
//! hotkey suspension, topmost restoration and per-editor cleanup/publication behavior.

use crate::{
    app::{LiveSplitOne, windows::dispatch::RoutedWindow},
    ui::windows::{
        ABOUT_WINDOW_KEY, AUTO_SPLITTER_WINDOW_KEY, LAYOUT_EDITOR_WINDOW_KEY, MAIN_WINDOW_KEY,
        SETTINGS_WINDOW_KEY, SPLITS_EDITOR_WINDOW_KEY,
    },
};
use livesplit_gui::WindowKey;

impl LiveSplitOne {
    pub fn has_window(&self, key: WindowKey) -> bool {
        match key {
            MAIN_WINDOW_KEY => self.main_window.is_some(),
            AUTO_SPLITTER_WINDOW_KEY => self.auto_splitter_settings.is_some(),
            SPLITS_EDITOR_WINDOW_KEY => self.splits_editor.is_some(),
            LAYOUT_EDITOR_WINDOW_KEY => self.layout_editor.is_some(),
            SETTINGS_WINDOW_KEY => self.settings_window.is_some(),
            ABOUT_WINDOW_KEY => self.about_window.is_some(),
            _ => self.dialogs.contains_key(&key),
        }
    }

    pub fn window(&self, key: WindowKey) -> Option<&(dyn RoutedWindow + '_)> {
        match key {
            MAIN_WINDOW_KEY => self
                .main_window
                .as_ref()
                .map(|window| window as &dyn RoutedWindow),
            AUTO_SPLITTER_WINDOW_KEY => self
                .auto_splitter_settings
                .as_ref()
                .map(|window| window as &dyn RoutedWindow),
            SPLITS_EDITOR_WINDOW_KEY => self
                .splits_editor
                .as_ref()
                .map(|window| window as &dyn RoutedWindow),
            LAYOUT_EDITOR_WINDOW_KEY => self
                .layout_editor
                .as_ref()
                .map(|window| window as &dyn RoutedWindow),
            SETTINGS_WINDOW_KEY => self
                .settings_window
                .as_ref()
                .map(|window| window as &dyn RoutedWindow),
            ABOUT_WINDOW_KEY => self
                .about_window
                .as_ref()
                .map(|window| window as &dyn RoutedWindow),
            _ => {
                let window = self.dialogs.get(&key)?;
                Some(window.as_ref())
            }
        }
    }

    pub fn sync_main_window_dialog_state(&mut self) {
        // Ordinary editors and modal dialogs own input until they close. The
        // modeless module settings own it only while focused: returning to the
        // game must restore both global hotkeys and the timer's topmost level.
        let settings_focused = self
            .auto_splitter_settings
            .as_ref()
            .is_some_and(|window| window.focused());
        let suspended = self.has_other_auxiliary_windows() || settings_focused;
        self.set_main_window_hotkeys_suspended(suspended);

        if let Some(window) = self.main_window.as_mut() {
            window.editing_auto_splitter = self.auto_splitter_settings.is_some();
            window.set_always_on_top_suspended(suspended);
        }
    }

    /// Logical auxiliary lifetimes, independent of native focus or hook state.
    /// An open file chooser counts as one: it is modal to the whole application.
    pub fn has_auxiliary_windows(&self) -> bool {
        self.auto_splitter_settings.is_some() || self.has_other_auxiliary_windows()
    }

    pub fn has_other_auxiliary_windows(&self) -> bool {
        self.file_choice.is_some()
            || self.splits_editor.is_some()
            || self.layout_editor.is_some()
            || self.settings_window.is_some()
            || self.about_window.is_some()
            || !self.dialogs.is_empty()
    }

    /// Unregister hooks and suppress in-flight/local hotkey input together.
    /// Non-hotkey command producers retain their independent admission policy.
    pub fn set_main_window_hotkeys_suspended(&mut self, suspended: bool) {
        if let Some(main) = &mut self.main_window {
            main.set_hotkeys_suspended(suspended);
        } else {
            self.hotkey_blocker.set_blocked(suspended);
        }
    }

    #[cfg(test)]
    pub fn window_mut(&mut self, key: WindowKey) -> Option<&mut (dyn RoutedWindow + '_)> {
        self.window_and_redraw_mut(key).map(|(window, _)| window)
    }

    /// Split the explicit application redraw input from the selected content.
    /// Resize/scale callbacks can change shared layout state and therefore retain
    /// their application-wide redraw policy rather than only repainting the owner.
    pub fn window_and_redraw_mut(
        &mut self,
        key: WindowKey,
    ) -> Option<(&mut (dyn RoutedWindow + '_), &mut bool)> {
        let window = match key {
            MAIN_WINDOW_KEY => self
                .main_window
                .as_mut()
                .map(|window| window as &mut dyn RoutedWindow),
            AUTO_SPLITTER_WINDOW_KEY => self
                .auto_splitter_settings
                .as_mut()
                .map(|window| window as &mut dyn RoutedWindow),
            SPLITS_EDITOR_WINDOW_KEY => self
                .splits_editor
                .as_mut()
                .map(|window| window as &mut dyn RoutedWindow),
            LAYOUT_EDITOR_WINDOW_KEY => self
                .layout_editor
                .as_mut()
                .map(|window| window as &mut dyn RoutedWindow),
            SETTINGS_WINDOW_KEY => self
                .settings_window
                .as_mut()
                .map(|window| window as &mut dyn RoutedWindow),
            ABOUT_WINDOW_KEY => self
                .about_window
                .as_mut()
                .map(|window| window as &mut dyn RoutedWindow),
            _ => {
                let window = self.dialogs.get_mut(&key)?;
                Some(window.as_mut())
            }
        }?;
        Some((window, &mut self.global_redraw_requested))
    }

    pub fn close_window(&mut self, key: WindowKey) {
        // The app removes its state before the native window disappears, so
        // on_window_closed may report the same close again. Do not repeat
        // cleanup or dialog-state synchronization for that acknowledgement.
        if !self.has_window(key) {
            return;
        }

        self.remove_window_tree(key, false);
        self.sync_main_window_dialog_state();
    }

    // Remove a whole ownership subtree before publishing its final dialog
    // state. Recursive calls must not temporarily unblock hotkeys or restore
    // topmost while the owner and its remaining children are still closing.
    fn remove_window_tree(&mut self, key: WindowKey, apply_layout: bool) {
        self.workflow_dialogs.remove(&key);
        self.modal_hosts.remove(&key);
        // A chooser's answer would continue work of a window that is gone.
        self.abandon_file_choice_of(key);
        self.dialog_links.forget_owner(key);
        let direct_owner = self.window_owner.get(&key).copied();
        let owned_windows = self.owned_windows.remove(&key).unwrap_or_default();

        for child_key in owned_windows {
            self.remove_window_tree(child_key, false);
        }

        if let Some(owner) = self.window_owner.remove(&key) {
            let remove_owner_entry = self.owned_windows.get_mut(&owner).is_some_and(|children| {
                children.retain(|child| *child != key);
                children.is_empty()
            });

            if remove_owner_entry {
                self.owned_windows.remove(&owner);
            }
        }

        match key {
            MAIN_WINDOW_KEY => {
                if self.auto_splitter_settings.is_some() {
                    self.remove_window_tree(AUTO_SPLITTER_WINDOW_KEY, false);
                }
                self.main_window = None;

                if self.splits_editor.is_some() {
                    self.remove_window_tree(SPLITS_EDITOR_WINDOW_KEY, false);
                }

                if self.layout_editor.is_some() {
                    self.remove_window_tree(LAYOUT_EDITOR_WINDOW_KEY, false);
                }

                if self.settings_window.is_some() {
                    self.remove_window_tree(SETTINGS_WINDOW_KEY, false);
                }

                if self.about_window.is_some() {
                    self.remove_window_tree(ABOUT_WINDOW_KEY, false);
                }
            }
            AUTO_SPLITTER_WINDOW_KEY => self.auto_splitter_settings = None,
            SPLITS_EDITOR_WINDOW_KEY => {
                self.sum_of_best_cleaning = None;
                self.splits_editor = None;

                if let Some(main) = &mut self.main_window {
                    main.resume_auto_splitter_load();
                }
            }
            LAYOUT_EDITOR_WINDOW_KEY => {
                self.layout_editor = None;

                if apply_layout {
                    self.shared_layout.close_editor_and_commit();
                } else {
                    self.shared_layout.close_editor_and_discard();
                }
            }
            SETTINGS_WINDOW_KEY => {
                self.settings_window = None;
                self.restore_ui_preferences_from_config();
            }
            ABOUT_WINDOW_KEY => {
                self.about_window = None;
            }
            _ => {
                self.dialogs.remove(&key);

                if direct_owner == Some(SPLITS_EDITOR_WINDOW_KEY)
                    && self.sum_of_best_cleaning.is_some()
                {
                    self.sum_of_best_cleaning = None;
                }
            }
        }
    }

    pub fn close_layout_editor(&mut self, apply: bool) {
        if self.layout_editor.is_none() {
            return;
        }

        // Use the same ownership cleanup as every other close path, including
        // any prompts owned by the editor; only its commit/discard choice differs.
        self.remove_window_tree(LAYOUT_EDITOR_WINDOW_KEY, apply);
        self.sync_main_window_dialog_state();
    }
}
