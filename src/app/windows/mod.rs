//! The application's open windows, and what opens, closes and routes them.
//!
//! `Registry` holds every open window: the main window, the single-instance
//! auxiliary windows, the dialogs, which window owns each dialog, and each
//! window's host for native modals. It looks windows up by key, and it
//! decides the owner a new dialog gets: the requested window while that is
//! open, otherwise the main window. The rest of the window policy is
//! implemented on the application by this module's children: `open` opens the
//! auxiliary windows, `dialogs` the owned dialogs, `lifecycle` closes windows
//! and publishes the main window's hotkey and always-on-top state, `links`
//! opens links from dialogs, and `dispatch` routes window results after
//! releasing the borrow of the originating content. Those children change
//! the registry's fields directly; everything else goes through its methods.

pub mod dialogs;
pub mod dispatch;
pub mod lifecycle;
pub mod links;
pub mod open;
pub mod ownership;

use crate::{
    app::windows::dispatch::RoutedWindow,
    ui::windows::{
        ABOUT_WINDOW_KEY, AUTO_SPLITTER_WINDOW_KEY, AboutWindow, AutoSplitterWindow,
        FIRST_DIALOG_WINDOW_KEY_RAW, LAYOUT_EDITOR_WINDOW_KEY, LayoutEditorWindow, MAIN_WINDOW_KEY,
        MainWindow, SETTINGS_WINDOW_KEY, SPLITS_EDITOR_WINDOW_KEY, SettingsWindow,
        SplitsEditorWindow,
    },
};
use livesplit_gui::{NativeModalHost, WindowKey};
use std::collections::HashMap;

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
            MAIN_WINDOW_KEY => main,
            AUTO_SPLITTER_WINDOW_KEY => auto_splitter,
            SPLITS_EDITOR_WINDOW_KEY => splits_editor,
            LAYOUT_EDITOR_WINDOW_KEY => layout_editor,
            SETTINGS_WINDOW_KEY => settings,
            ABOUT_WINDOW_KEY => about,
        )
    };
    (@array($registry:ident, $borrow:ident, $as:ty); $($key:ident => $field:ident,)*) => {
        [$($registry.$field.$borrow().map(|window| window as $as),)*]
    };
    (@lookup($registry:ident, $borrow:ident, $as:ty, $key_value:expr, $dialog:expr);
        $($key:ident => $field:ident,)*) => {
        match $key_value {
            $($key => $registry.$field.$borrow().map(|window| window as $as),)*
            _ => $dialog,
        }
    };
}

/// The window a new dialog is owned by, as `Registry::dialog_owner` chose
/// it. Only that choice makes one, so a dialog cannot be recorded under a
/// window that is not open.
struct DialogOwner(WindowKey);

/// Every open window of the application, by kind and by key.
///
/// Each single-instance window has its own slot, so code that needs one
/// gets its concrete type without a downcast. Dialogs are only reachable as
/// routed windows by key; what their answers do belongs to the command
/// handlers. Only this module's children fill or empty the slots.
pub struct Registry {
    ownership: ownership::Tree,
    main: Option<MainWindow>,
    splits_editor: Option<SplitsEditorWindow>,
    auto_splitter: Option<AutoSplitterWindow>,
    layout_editor: Option<LayoutEditorWindow>,
    settings: Option<SettingsWindow>,
    about: Option<AboutWindow>,
    dialogs: HashMap<WindowKey, Box<dyn RoutedWindow>>,
    // Every open window's host for native modals, such as file choosers.
    modal_hosts: HashMap<WindowKey, NativeModalHost>,
    // The raw key the next dialog gets. Dialog keys are never reused.
    next_dialog_key: u64,
}

impl Registry {
    /// A registry holding only `main`. Windowless tests start without one.
    pub fn new(main: Option<MainWindow>) -> Self {
        Self {
            ownership: ownership::Tree::default(),
            main,
            splits_editor: None,
            auto_splitter: None,
            layout_editor: None,
            settings: None,
            about: None,
            dialogs: HashMap::new(),
            modal_hosts: HashMap::new(),
            next_dialog_key: FIRST_DIALOG_WINDOW_KEY_RAW,
        }
    }

    pub fn main(&self) -> Option<&MainWindow> {
        self.main.as_ref()
    }

    pub fn main_mut(&mut self) -> Option<&mut MainWindow> {
        self.main.as_mut()
    }

    pub fn splits_editor(&self) -> Option<&SplitsEditorWindow> {
        self.splits_editor.as_ref()
    }

    pub fn splits_editor_mut(&mut self) -> Option<&mut SplitsEditorWindow> {
        self.splits_editor.as_mut()
    }

    pub fn auto_splitter(&self) -> Option<&AutoSplitterWindow> {
        self.auto_splitter.as_ref()
    }

    pub fn auto_splitter_mut(&mut self) -> Option<&mut AutoSplitterWindow> {
        self.auto_splitter.as_mut()
    }

    pub fn layout_editor(&self) -> Option<&LayoutEditorWindow> {
        self.layout_editor.as_ref()
    }

    pub fn layout_editor_mut(&mut self) -> Option<&mut LayoutEditorWindow> {
        self.layout_editor.as_mut()
    }

    pub fn settings(&self) -> Option<&SettingsWindow> {
        self.settings.as_ref()
    }

    pub fn settings_mut(&mut self) -> Option<&mut SettingsWindow> {
        self.settings.as_mut()
    }

    pub fn about(&self) -> Option<&AboutWindow> {
        self.about.as_ref()
    }

    pub fn about_mut(&mut self) -> Option<&mut AboutWindow> {
        self.about.as_mut()
    }

    /// The main window and the splits editor at once, or None unless both
    /// are open. Applying the editor's run changes both.
    pub fn main_and_splits_editor_mut(
        &mut self,
    ) -> Option<(&mut MainWindow, &mut SplitsEditorWindow)> {
        Some((self.main.as_mut()?, self.splits_editor.as_mut()?))
    }

    /// The main window and the auto splitter settings at once, or None
    /// unless both are open. Applying the settings reads the main window's
    /// runtime.
    pub fn main_and_auto_splitter_mut(&mut self) -> Option<(&MainWindow, &mut AutoSplitterWindow)> {
        Some((self.main.as_ref()?, self.auto_splitter.as_mut()?))
    }

    pub fn contains(&self, key: WindowKey) -> bool {
        self.get(key).is_some()
    }

    pub fn get(&self, key: WindowKey) -> Option<&(dyn RoutedWindow + '_)> {
        singleton_windows!(lookup(self, as_ref, &dyn RoutedWindow, key, {
            let window = self.dialogs.get(&key)?;
            Some(window.as_ref())
        }))
    }

    pub fn get_mut(&mut self, key: WindowKey) -> Option<&mut (dyn RoutedWindow + '_)> {
        singleton_windows!(lookup(self, as_mut, &mut dyn RoutedWindow, key, {
            let window = self.dialogs.get_mut(&key)?;
            Some(window.as_mut())
        }))
    }

    /// Every open window, the single-instance windows before the dialogs.
    pub fn iter(&self) -> impl Iterator<Item = &(dyn RoutedWindow + '_)> {
        let singletons = singleton_windows!(array(self, as_ref, &dyn RoutedWindow));
        let dialogs = self.dialogs.values().map(|window| &**window as _);
        singletons.into_iter().flatten().chain(dialogs)
    }

    /// Every open window, mutably, in the same order as `iter`.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut (dyn RoutedWindow + '_)> {
        let singletons = singleton_windows!(array(self, as_mut, &mut dyn RoutedWindow));
        let dialogs = self.dialogs.values_mut().map(|window| &mut **window as _);
        singletons.into_iter().flatten().chain(dialogs)
    }

    pub fn has_dialogs(&self) -> bool {
        !self.dialogs.is_empty()
    }

    /// The newest dialog `owner` owns that is still open.
    pub fn newest_dialog_of(&self, owner: WindowKey) -> Option<WindowKey> {
        self.ownership
            .children(owner)
            .iter()
            .rev()
            .find(|key| self.dialogs.contains_key(key))
            .copied()
    }

    /// The owner a dialog requested for `requested` gets: that window while
    /// it is open, otherwise the main window, and None once the main window
    /// has closed too.
    fn dialog_owner(&self, requested: WindowKey) -> Option<DialogOwner> {
        if self.contains(requested) {
            Some(DialogOwner(requested))
        } else if self.main.is_some() {
            Some(DialogOwner(MAIN_WINDOW_KEY))
        } else {
            None
        }
    }

    /// Record a dialog owned by `owner`, built by `build` from its new key
    /// and that owner's key, and return the dialog's key. The dialog and the
    /// ownership tree are given the same owner.
    fn insert_dialog(
        &mut self,
        DialogOwner(owner): DialogOwner,
        build: impl FnOnce(WindowKey, WindowKey) -> Box<dyn RoutedWindow>,
    ) -> WindowKey {
        let key = self.allocate_dialog_key();
        self.ownership.insert(key, owner);
        self.dialogs.insert(key, build(key, owner));
        key
    }

    fn allocate_dialog_key(&mut self) -> WindowKey {
        let key = WindowKey::new(self.next_dialog_key);
        self.next_dialog_key += 1;
        key
    }

    /// Remember `key`'s host for native modals until the window closes.
    pub fn set_modal_host(&mut self, key: WindowKey, host: NativeModalHost) {
        self.modal_hosts.insert(key, host);
    }

    pub fn modal_host(&self, key: WindowKey) -> Option<&NativeModalHost> {
        self.modal_hosts.get(&key)
    }

    /// Install a splits editor without what opening one needs, such as a
    /// main window to begin the edit session from.
    #[cfg(test)]
    pub fn set_splits_editor(&mut self, editor: SplitsEditorWindow) {
        self.splits_editor = Some(editor);
    }

    /// Install a layout editor without what opening one needs, and return it.
    #[cfg(test)]
    pub fn set_layout_editor(&mut self, editor: LayoutEditorWindow) -> &mut LayoutEditorWindow {
        self.layout_editor.insert(editor)
    }

    /// Drop the main window's content without the lifecycle's cleanup, for
    /// tests of what happens once it is gone.
    #[cfg(test)]
    pub fn take_main(&mut self) -> Option<MainWindow> {
        self.main.take()
    }

    /// Take Settings out without the lifecycle's cleanup, so a test can keep
    /// the window's content past its application.
    #[cfg(test)]
    pub fn take_settings(&mut self) -> Option<SettingsWindow> {
        self.settings.take()
    }

    #[cfg(test)]
    pub fn ownership(&self) -> &ownership::Tree {
        &self.ownership
    }

    /// Add a dialog built by `build` from its new key without recording an
    /// owner, so a windowless test can have dialogs without the windows
    /// that would own them.
    #[cfg(test)]
    pub fn insert_unowned_dialog(
        &mut self,
        build: impl FnOnce(WindowKey) -> Box<dyn RoutedWindow>,
    ) -> WindowKey {
        let key = self.allocate_dialog_key();
        self.dialogs.insert(key, build(key));
        key
    }

    #[cfg(test)]
    pub fn dialog_keys(&self) -> impl Iterator<Item = WindowKey> + '_ {
        self.dialogs.keys().copied()
    }

    #[cfg(test)]
    pub fn dialog_count(&self) -> usize {
        self.dialogs.len()
    }
}
