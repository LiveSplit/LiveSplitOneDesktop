//! Owns the existing message, question and text-prompt window construction helpers.
//! Workflow decisions and window teardown live elsewhere. UI-thread callers supply
//! owned content/configuration; owner fallback, key allocation, ownership-map insertion
//! and final blocker/topmost synchronization happen in this order.

use crate::{
    app::LiveSplitOne,
    windows::{
        MAIN_WINDOW_KEY, MessageDialogKind, MessageDialogWindow, QuestionDialogConfig,
        TextPromptDialogConfig, TextPromptDialogWindow,
    },
};
use livesplit_gui::WindowKey;

impl LiveSplitOne {
    pub fn open_message_dialog(
        &mut self,
        owner: WindowKey,
        title: String,
        description: String,
        kind: MessageDialogKind,
    ) {
        let language = self.ui_state.language.reader();
        // These dialogs retain their widget styles until closed. Capture one
        // resolved choice for the entire tree; live labels keep their separate
        // reader, and native theme continues to follow the window definition.
        let appearance = self.ui_state.appearance.get();

        self.open_dialog_window(
            owner,
            move |key, owner, title, description, kind| {
                MessageDialogWindow::message(
                    key,
                    owner,
                    title,
                    description,
                    kind,
                    language,
                    appearance,
                )
            },
            title,
            description,
            kind,
        );
    }

    pub fn open_question_dialog(&mut self, owner: WindowKey, config: QuestionDialogConfig) {
        let title = config.title.clone();
        let description = config.description.clone();
        let config_for_builder = config.clone();
        let language = self.ui_state.language.reader();
        let appearance = self.ui_state.appearance.get();

        self.open_dialog_window(
            owner,
            move |key, owner, _, _, _| {
                MessageDialogWindow::question(
                    key,
                    owner,
                    config_for_builder.clone(),
                    language,
                    appearance,
                )
            },
            title,
            description,
            MessageDialogKind::Question,
        );
    }

    pub fn open_text_prompt_dialog(&mut self, owner: WindowKey, config: TextPromptDialogConfig) {
        let owner = if self.has_window(owner) {
            owner
        } else if self.main_window.is_some() {
            MAIN_WINDOW_KEY
        } else {
            return;
        };

        let key = WindowKey::new(self.next_dialog_key);
        self.next_dialog_key += 1;
        self.set_main_window_hotkeys_suspended(true);
        self.window_owner.insert(key, owner);
        self.owned_windows.entry(owner).or_default().push(key);

        self.dialogs.insert(
            key,
            Box::new(TextPromptDialogWindow::new(
                key,
                owner,
                config,
                self.ui_state.language.reader(),
                self.ui_state.appearance.reader(),
                &self.popups,
            )),
        );

        self.sync_main_window_dialog_state();
    }

    fn open_dialog_window(
        &mut self,
        owner: WindowKey,
        build: impl FnOnce(
            WindowKey,
            WindowKey,
            String,
            String,
            MessageDialogKind,
        ) -> MessageDialogWindow,
        title: String,
        description: String,
        kind: MessageDialogKind,
    ) {
        let owner = if self.has_window(owner) {
            owner
        } else if self.main_window.is_some() {
            MAIN_WINDOW_KEY
        } else {
            return;
        };

        let key = WindowKey::new(self.next_dialog_key);
        self.next_dialog_key += 1;
        self.set_main_window_hotkeys_suspended(true);
        self.window_owner.insert(key, owner);
        self.owned_windows.entry(owner).or_default().push(key);
        self.dialogs
            .insert(key, Box::new(build(key, owner, title, description, kind)));
        self.sync_main_window_dialog_state();
    }
}
