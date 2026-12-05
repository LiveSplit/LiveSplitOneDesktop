//! Opens message, question and text prompt dialogs.
//!
//! Every dialog has an owner window and closes with it; one whose owner has
//! already closed is owned by the main window instead. Opening suspends the
//! main window's hotkeys, has the window registry allocate the dialog's key,
//! record the owner and build the dialog, and then publishes the resulting
//! dialog state. What a
//! dialog's answer does belongs to the command handlers.

use crate::{
    app::{LiveSplitOne, windows::dispatch::RoutedWindow},
    localization::Label,
    ui::{
        commands::PromptDialogConfig,
        editor_controls::EditorControls,
        windows::{
            MessageDialogKind, MessageDialogWindow, QuestionDialogConfig, TextPromptDialogWindow,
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
        let language = self.ui_state.language.reader();
        let appearance = self.ui_state.appearance.reader();

        self.open_dialog(owner, move |key, owner, controls| {
            Box::new(TextPromptDialogWindow::new(
                key, owner, config, language, appearance, controls,
            ))
        })
    }

    /// Register a dialog built by `build` from its new key, its owner and the
    /// editor controls. A dialog whose owner has closed is owned by the main
    /// window instead, and none opens once the main window is gone too.
    fn open_dialog(
        &mut self,
        owner: WindowKey,
        build: impl FnOnce(WindowKey, WindowKey, &EditorControls) -> Box<dyn RoutedWindow>,
    ) -> Option<WindowKey> {
        let owner = self.windows.dialog_owner(owner)?;
        self.set_main_window_hotkeys_suspended(true);
        let controls = &self.controls;
        let key = self
            .windows
            .insert_dialog(owner, |key, owner| build(key, owner, controls));
        self.sync_main_window_dialog_state();
        Some(key)
    }
}
