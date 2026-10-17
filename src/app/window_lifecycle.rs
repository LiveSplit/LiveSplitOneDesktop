//! Owns existing window lookup, logical ownership, close/teardown and widget dispatch.
//! Command/workflow decisions and native framework callbacks remain elsewhere; this
//! is a namespace split rather than the later window-registry design. UI-thread calls
//! preserve current recursion/removal order, idempotent close acknowledgment, modal
//! blocking, topmost restoration and per-editor cleanup/publication behavior.

use livesplit_gui::{
    WindowKey,
    widgets::{WidgetEvent, WidgetUpdate},
};

use super::LiveSplitOne;
use crate::windows::{
    ABOUT_WINDOW_KEY, LAYOUT_EDITOR_WINDOW_KEY, MAIN_WINDOW_KEY, SETTINGS_WINDOW_KEY,
    SPLITS_EDITOR_WINDOW_KEY, WindowWidget,
};

impl LiveSplitOne {
    pub(super) fn has_window(&self, key: WindowKey) -> bool {
        match key {
            MAIN_WINDOW_KEY => self.main_window.is_some(),
            SPLITS_EDITOR_WINDOW_KEY => self.splits_editor.is_some(),
            LAYOUT_EDITOR_WINDOW_KEY => self.layout_editor.is_some(),
            SETTINGS_WINDOW_KEY => self.settings_window.is_some(),
            ABOUT_WINDOW_KEY => self.about_window.is_some(),
            _ => self.dialogs.contains_key(&key),
        }
    }

    pub(super) fn window(&self, key: WindowKey) -> Option<&(dyn WindowWidget + '_)> {
        match key {
            MAIN_WINDOW_KEY => self
                .main_window
                .as_ref()
                .map(|window| window as &dyn WindowWidget),
            SPLITS_EDITOR_WINDOW_KEY => self
                .splits_editor
                .as_ref()
                .map(|window| window as &dyn WindowWidget),
            LAYOUT_EDITOR_WINDOW_KEY => self
                .layout_editor
                .as_ref()
                .map(|window| window as &dyn WindowWidget),
            SETTINGS_WINDOW_KEY => self
                .settings_window
                .as_ref()
                .map(|window| window as &dyn WindowWidget),
            ABOUT_WINDOW_KEY => self
                .about_window
                .as_ref()
                .map(|window| window as &dyn WindowWidget),
            _ => {
                let window = self.dialogs.get(&key)?;
                Some(window.as_ref())
            }
        }
    }

    pub(super) fn window_has_open_dialog(&self, key: WindowKey) -> bool {
        self.owned_windows.get(&key).is_some_and(|children| {
            children
                .iter()
                .any(|child| self.dialogs.contains_key(child))
        })
    }

    pub(super) fn sync_main_window_dialog_state(&mut self) {
        self.main_window_command_blocker
            .set_blocked(self.window_has_open_dialog(MAIN_WINDOW_KEY));

        // Centralize the effects of opening/closing auxiliary windows alongside
        // modal hotkey blocking. Topmost has a wider scope: even non-modal
        // editors should not be covered by the timer, but they should not stop
        // timer commands. Recompute from all windows so nested dialogs or closing
        // one of several editors cannot restore topmost prematurely.
        let suspend_topmost = self.splits_editor.is_some()
            || self.layout_editor.is_some()
            || self.settings_window.is_some()
            || self.about_window.is_some()
            || !self.dialogs.is_empty();
        if let Some(window) = self.main_window.as_mut() {
            window.set_always_on_top_suspended(suspend_topmost);
        }
    }

    pub(super) fn window_mut(&mut self, key: WindowKey) -> Option<&mut (dyn WindowWidget + '_)> {
        match key {
            MAIN_WINDOW_KEY => self
                .main_window
                .as_mut()
                .map(|window| window as &mut dyn WindowWidget),
            SPLITS_EDITOR_WINDOW_KEY => self
                .splits_editor
                .as_mut()
                .map(|window| window as &mut dyn WindowWidget),
            LAYOUT_EDITOR_WINDOW_KEY => self
                .layout_editor
                .as_mut()
                .map(|window| window as &mut dyn WindowWidget),
            SETTINGS_WINDOW_KEY => self
                .settings_window
                .as_mut()
                .map(|window| window as &mut dyn WindowWidget),
            ABOUT_WINDOW_KEY => self
                .about_window
                .as_mut()
                .map(|window| window as &mut dyn WindowWidget),
            _ => {
                let window = self.dialogs.get_mut(&key)?;
                Some(window.as_mut())
            }
        }
    }

    pub(super) fn close_window(&mut self, key: WindowKey) {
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
                    && self
                        .sum_of_best_cleaning
                        .as_ref()
                        .and_then(|state| state.current.as_ref())
                        .is_some()
                {
                    self.sum_of_best_cleaning = None;
                }
            }
        }
    }

    pub(super) fn close_layout_editor(&mut self, apply: bool) {
        if self.layout_editor.is_none() {
            return;
        }
        // Use the same ownership cleanup as every other close path, including
        // any prompts owned by the editor; only its commit/discard choice differs.
        self.remove_window_tree(LAYOUT_EDITOR_WINDOW_KEY, apply);
        self.sync_main_window_dialog_state();
    }

    pub(super) fn dispatch_window_event(&mut self, key: WindowKey, event: WidgetEvent<'_>) -> bool {
        let update = self
            .window_mut(key)
            .map(|window| window.handle_event(event))
            .unwrap_or_else(WidgetUpdate::none);
        self.apply_update(update)
    }

    pub(super) fn dispatch_popup_state_changed(&mut self, key: WindowKey) -> bool {
        let update = self
            .window_mut(key)
            .map(WindowWidget::popup_state_changed)
            .unwrap_or_else(WidgetUpdate::none);
        self.apply_update(update)
    }
}
