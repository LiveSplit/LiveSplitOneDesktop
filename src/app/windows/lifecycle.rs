//! Closes windows and publishes what the open windows mean for the main
//! window.
//!
//! Closing a window also closes every window it owns and runs the cleanup
//! each window's kind needs. The main window's hotkey and always-on-top
//! state is published only once the whole tree is gone, so a half-closed
//! tree never turns them back on. Closing a window that is already gone does
//! nothing: the native window reports a close the application already
//! performed.

use crate::{
    app::LiveSplitOne,
    ui::windows::{
        ABOUT_WINDOW_KEY, AUTO_SPLITTER_WINDOW_KEY, LAYOUT_EDITOR_WINDOW_KEY, MAIN_WINDOW_KEY,
        SETTINGS_WINDOW_KEY, SPLITS_EDITOR_WINDOW_KEY,
    },
};
use livesplit_gui::WindowKey;

/// What becomes of a closing window's unfinished work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The window is dismissed, or closes with its owner. The layout editor
    /// discards its edits, and a dialog of the splits editor cancels a
    /// pending sum of best cleaning.
    Discard,
    /// The user finished the window. The layout editor applies its edits,
    /// and an answer to the sum of best cleaning question keeps the pending
    /// cleaning for the continuation that follows.
    Commit,
}

impl LiveSplitOne {
    pub fn sync_main_window_dialog_state(&mut self) {
        // Ordinary editors and modal dialogs own input until they close. The
        // modeless module settings own it only while focused: returning to the
        // game must restore both global hotkeys and the timer's topmost level.
        let settings_focused = self
            .windows
            .auto_splitter()
            .is_some_and(|window| window.focused());
        let suspended = self.has_other_auxiliary_windows() || settings_focused;
        self.set_main_window_hotkeys_suspended(suspended);

        if let Some(window) = &mut self.windows.main {
            window.set_editing_auto_splitter(self.windows.auto_splitter.is_some());
            window.set_always_on_top_suspended(suspended);
        }
    }

    /// Logical auxiliary lifetimes, independent of native focus or hook state.
    /// An open file chooser counts as one: it is modal to the whole application.
    pub fn has_auxiliary_windows(&self) -> bool {
        self.windows.auto_splitter().is_some() || self.has_other_auxiliary_windows()
    }

    pub fn has_other_auxiliary_windows(&self) -> bool {
        self.pending.chooser_open()
            || self.windows.splits_editor().is_some()
            || self.windows.layout_editor().is_some()
            || self.windows.settings().is_some()
            || self.windows.about().is_some()
            || self.windows.has_dialogs()
    }

    /// Unregister hooks and suppress in-flight/local hotkey input together.
    /// Non-hotkey command producers retain their independent admission policy.
    pub fn set_main_window_hotkeys_suspended(&mut self, suspended: bool) {
        if let Some(main) = self.windows.main_mut() {
            main.set_hotkeys_suspended(suspended);
        } else {
            self.hotkey_blocker.set_blocked(suspended);
        }
    }

    /// Dismiss a window and every window it owns.
    pub fn close_window(&mut self, key: WindowKey) {
        self.close_window_with(key, Outcome::Discard);
    }

    /// Close a window, and dismiss every window it owns.
    pub fn close_window_with(&mut self, key: WindowKey, outcome: Outcome) {
        // The app removes its state before the native window disappears, so
        // on_window_closed may report the same close again. Do not repeat
        // cleanup or dialog-state synchronization for that acknowledgement.
        if !self.windows.contains(key) {
            return;
        }

        self.remove_window_tree(key, outcome);
        self.sync_main_window_dialog_state();
    }

    // Remove a whole ownership subtree before publishing its final dialog
    // state. Recursive calls must not temporarily unblock hotkeys or restore
    // topmost while the owner and its remaining children are still closing.
    fn remove_window_tree(&mut self, key: WindowKey, outcome: Outcome) {
        self.pending.forget_dialog(key);
        self.windows.modal_hosts.remove(&key);
        // A chooser's answer would continue work of a window that is gone.
        self.abandon_file_choice_of(key);
        self.dialog_links.forget_owner(key);

        for child_key in self.windows.ownership.take_children(key) {
            self.remove_window_tree(child_key, Outcome::Discard);
        }

        // Closing the children removed only their own entries, so this is
        // still the owner the window had when its close began.
        let direct_owner = self.windows.ownership.remove(key);

        match key {
            MAIN_WINDOW_KEY => {
                if self.windows.auto_splitter().is_some() {
                    self.remove_window_tree(AUTO_SPLITTER_WINDOW_KEY, Outcome::Discard);
                }
                self.windows.main = None;

                if self.windows.splits_editor().is_some() {
                    self.remove_window_tree(SPLITS_EDITOR_WINDOW_KEY, Outcome::Discard);
                }

                if self.windows.layout_editor().is_some() {
                    self.remove_window_tree(LAYOUT_EDITOR_WINDOW_KEY, Outcome::Discard);
                }

                if self.windows.settings().is_some() {
                    self.remove_window_tree(SETTINGS_WINDOW_KEY, Outcome::Discard);
                }

                if self.windows.about().is_some() {
                    self.remove_window_tree(ABOUT_WINDOW_KEY, Outcome::Discard);
                }
            }
            AUTO_SPLITTER_WINDOW_KEY => self.windows.auto_splitter = None,
            SPLITS_EDITOR_WINDOW_KEY => {
                self.pending.cancel_cleaning();
                self.windows.splits_editor = None;

                if let Some(main) = self.windows.main_mut() {
                    main.resume_auto_splitter_load();
                }
            }
            LAYOUT_EDITOR_WINDOW_KEY => {
                self.windows.layout_editor = None;

                match outcome {
                    Outcome::Commit => self.shared_layout.close_editor_and_commit(),
                    Outcome::Discard => self.shared_layout.close_editor_and_discard(),
                }
            }
            SETTINGS_WINDOW_KEY => {
                self.windows.settings = None;
                self.restore_ui_preferences_from_config();
            }
            ABOUT_WINDOW_KEY => {
                self.windows.about = None;
            }
            _ => {
                self.windows.dialogs.remove(&key);

                if direct_owner == Some(SPLITS_EDITOR_WINDOW_KEY) && outcome == Outcome::Discard {
                    self.pending.cancel_cleaning();
                }
            }
        }
    }

    pub fn close_layout_editor(&mut self, apply: bool) {
        // Use the same ownership cleanup as every other close path, including
        // any prompts owned by the editor; only its commit/discard choice differs.
        let outcome = if apply {
            Outcome::Commit
        } else {
            Outcome::Discard
        };
        self.close_window_with(LAYOUT_EDITOR_WINDOW_KEY, outcome);
    }
}
