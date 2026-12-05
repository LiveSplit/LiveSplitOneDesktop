//! Opens message, question and text prompt dialogs.
//!
//! Every dialog has an owner window and closes with it; one whose owner has
//! already closed is owned by the main window instead. Opening allocates the
//! dialog's key, suspends the main window's hotkeys, records the owner,
//! builds the dialog and then publishes the resulting dialog state. What a
//! dialog's answer does belongs to the command handlers.

use crate::{
    app::{LiveSplitOne, windows::dispatch::RoutedWindow},
    localization::Label,
    ui::{
        commands::PromptDialogConfig,
        windows::{
            MAIN_WINDOW_KEY, MessageDialogKind, MessageDialogWindow, QuestionDialogConfig,
            TextPromptDialogWindow,
        },
    },
};
use livesplit_gui::WindowKey;

impl LiveSplitOne {
    /// Open a message dialog and return its key, or None when neither its
    /// owner nor the main window is open.
    pub fn open_message_dialog(
        &mut self,
        owner: WindowKey,
        title: String,
        description: String,
        kind: MessageDialogKind,
    ) -> Option<WindowKey> {
        let language = self.ui_state.language.reader();
        // Owned dialogs may outlive a settings preview. Keep their appearance
        // tied to the same application as their native window definition.
        let appearance = self.ui_state.appearance.reader();

        self.open_dialog(owner, move |key, owner, _| {
            Box::new(MessageDialogWindow::message(
                key,
                owner,
                title,
                description,
                kind,
                language,
                appearance,
            ))
        })
    }

    /// Open an error message titled with the localized `title`, and return
    /// its key like `open_message_dialog`.
    pub fn open_error(
        &mut self,
        owner: WindowKey,
        title: Label,
        detail: String,
    ) -> Option<WindowKey> {
        let title = self.ui_state.resolve(title).to_owned();
        self.open_message_dialog(owner, title, detail, MessageDialogKind::Error)
    }

    /// Open a question dialog and return its key, or None when neither its
    /// owner nor the main window is open.
    pub fn open_question_dialog(
        &mut self,
        owner: WindowKey,
        config: QuestionDialogConfig,
    ) -> Option<WindowKey> {
        let language = self.ui_state.language.reader();
        let appearance = self.ui_state.appearance.reader();

        self.open_dialog(owner, move |key, owner, _| {
            Box::new(MessageDialogWindow::question(
                key, owner, config, language, appearance,
            ))
        })
    }

    /// Open a text prompt and return its key, or None when neither its owner
    /// nor the main window is open.
    pub fn open_prompt_dialog(
        &mut self,
        owner: WindowKey,
        config: PromptDialogConfig,
    ) -> Option<WindowKey> {
        self.open_dialog(owner, |key, owner, app| {
            Box::new(TextPromptDialogWindow::new(
                key,
                owner,
                config,
                app.ui_state.language.reader(),
                app.ui_state.appearance.reader(),
                &app.controls,
            ))
        })
    }

    /// Register a dialog built by `build` from its new key and its owner. A
    /// dialog whose owner has closed is owned by the main window instead, and
    /// none opens once the main window is gone too.
    fn open_dialog(
        &mut self,
        owner: WindowKey,
        build: impl FnOnce(WindowKey, WindowKey, &Self) -> Box<dyn RoutedWindow>,
    ) -> Option<WindowKey> {
        let owner = if self.has_window(owner) {
            owner
        } else if self.main_window.is_some() {
            MAIN_WINDOW_KEY
        } else {
            return None;
        };

        let key = WindowKey::new(self.next_dialog_key);
        self.next_dialog_key += 1;
        self.set_main_window_hotkeys_suspended(true);
        self.ownership.insert(key, owner);
        let window = build(key, owner, self);
        self.dialogs.insert(key, window);
        self.sync_main_window_dialog_state();
        Some(key)
    }
}
