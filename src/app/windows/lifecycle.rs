//! Looks up open windows and closes them.
//!
//! Closing a window also closes every window it owns and runs the cleanup
//! each window's kind needs. The main window's hotkey and always-on-top
//! state is published only once the whole tree is gone, so a half-closed
//! tree never turns them back on. Closing a window that is already gone does
//! nothing: the native window reports a close the application already
//! performed.

use crate::{
    app::{LiveSplitOne, windows::dispatch::RoutedWindow},
    ui::windows::{
        ABOUT_WINDOW_KEY, AUTO_SPLITTER_WINDOW_KEY, LAYOUT_EDITOR_WINDOW_KEY, MAIN_WINDOW_KEY,
        SETTINGS_WINDOW_KEY, SPLITS_EDITOR_WINDOW_KEY,
    },
};
use livesplit_gui::WindowKey;

/// Expand `$form` over every single-instance window, as `KEY => field`
/// pairs in the order the windows are enumerated in. Lookup by key and both
/// iterators are generated from this one list, so a new window cannot be
/// found by one and missed by another. The forms:
///
/// - `array(self, as_ref, &dyn RoutedWindow)`: an array of each window, or
///   None where it is closed, borrowed through `as_ref` or `as_mut`.
/// - `lookup(self, as_ref, &dyn RoutedWindow, key, dialog)`: the window with
///   `key`, or the `dialog` expression for any other key.
///
/// A macro rather than a table of accessor functions: the windows have
/// different types and are borrowed straight from their fields, so each
/// form needs the field names themselves.
macro_rules! singleton_windows {
    ($form:ident($($args:tt)*)) => {
        singleton_windows!(@$form($($args)*);
            MAIN_WINDOW_KEY => main_window,
            AUTO_SPLITTER_WINDOW_KEY => auto_splitter_settings,
            SPLITS_EDITOR_WINDOW_KEY => splits_editor,
            LAYOUT_EDITOR_WINDOW_KEY => layout_editor,
            SETTINGS_WINDOW_KEY => settings_window,
            ABOUT_WINDOW_KEY => about_window,
        )
    };
    (@array($app:ident, $borrow:ident, $as:ty); $($key:ident => $field:ident,)*) => {
        [$($app.$field.$borrow().map(|window| window as $as),)*]
    };
    (@lookup($app:ident, $borrow:ident, $as:ty, $key_value:expr, $dialog:expr);
        $($key:ident => $field:ident,)*) => {
        match $key_value {
            $($key => $app.$field.$borrow().map(|window| window as $as),)*
            _ => $dialog,
        }
    };
}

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
    pub fn has_window(&self, key: WindowKey) -> bool {
        self.window(key).is_some()
    }

    /// Every open window, the single-instance windows before the dialogs.
    pub fn open_windows(&self) -> impl Iterator<Item = &(dyn RoutedWindow + '_)> {
        let singletons = singleton_windows!(array(self, as_ref, &dyn RoutedWindow));
        let dialogs = self.dialogs.values().map(|window| &**window as _);
        singletons.into_iter().flatten().chain(dialogs)
    }

    /// Every open window, mutably, in the same order as `open_windows`.
    pub fn open_windows_mut(&mut self) -> impl Iterator<Item = &mut (dyn RoutedWindow + '_)> {
        let singletons = singleton_windows!(array(self, as_mut, &mut dyn RoutedWindow));
        let dialogs = self.dialogs.values_mut().map(|window| &mut **window as _);
        singletons.into_iter().flatten().chain(dialogs)
    }

    pub fn window(&self, key: WindowKey) -> Option<&(dyn RoutedWindow + '_)> {
        singleton_windows!(lookup(self, as_ref, &dyn RoutedWindow, key, {
            let window = self.dialogs.get(&key)?;
            Some(window.as_ref())
        }))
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
        let window = singleton_windows!(lookup(self, as_mut, &mut dyn RoutedWindow, key, {
            let window = self.dialogs.get_mut(&key)?;
            Some(window.as_mut())
        }))?;
        Some((window, &mut self.global_redraw_requested))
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
        if !self.has_window(key) {
            return;
        }

        self.remove_window_tree(key, outcome);
        self.sync_main_window_dialog_state();
    }

    // Remove a whole ownership subtree before publishing its final dialog
    // state. Recursive calls must not temporarily unblock hotkeys or restore
    // topmost while the owner and its remaining children are still closing.
    fn remove_window_tree(&mut self, key: WindowKey, outcome: Outcome) {
        self.workflow_dialogs.remove(&key);
        self.modal_hosts.remove(&key);
        // A chooser's answer would continue work of a window that is gone.
        self.abandon_file_choice_of(key);
        self.dialog_links.forget_owner(key);

        for child_key in self.ownership.take_children(key) {
            self.remove_window_tree(child_key, Outcome::Discard);
        }

        // Closing the children removed only their own entries, so this is
        // still the owner the window had when its close began.
        let direct_owner = self.ownership.remove(key);

        match key {
            MAIN_WINDOW_KEY => {
                if self.auto_splitter_settings.is_some() {
                    self.remove_window_tree(AUTO_SPLITTER_WINDOW_KEY, Outcome::Discard);
                }
                self.main_window = None;

                if self.splits_editor.is_some() {
                    self.remove_window_tree(SPLITS_EDITOR_WINDOW_KEY, Outcome::Discard);
                }

                if self.layout_editor.is_some() {
                    self.remove_window_tree(LAYOUT_EDITOR_WINDOW_KEY, Outcome::Discard);
                }

                if self.settings_window.is_some() {
                    self.remove_window_tree(SETTINGS_WINDOW_KEY, Outcome::Discard);
                }

                if self.about_window.is_some() {
                    self.remove_window_tree(ABOUT_WINDOW_KEY, Outcome::Discard);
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

                match outcome {
                    Outcome::Commit => self.shared_layout.close_editor_and_commit(),
                    Outcome::Discard => self.shared_layout.close_editor_and_discard(),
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
                    && outcome == Outcome::Discard
                    && self.sum_of_best_cleaning.is_some()
                {
                    self.sum_of_best_cleaning = None;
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
