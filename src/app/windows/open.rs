//! Opens the auxiliary windows: the auto splitter settings, the splits and
//! layout editors, Settings and About.
//!
//! Each auxiliary window exists at most once, so opening one that is already
//! open does nothing. The editors, Settings and About suspend the main
//! window's global hotkeys before they are created; the auto splitter
//! settings suspend them only while focused. An opener that creates a new
//! window publishes the resulting hotkey and always-on-top state last, once
//! the window is set up. Asking for the auto splitter settings may instead
//! show them in the open splits editor, or open that editor first and then
//! switch it to them.

use crate::{
    app::LiveSplitOne,
    storage::config::Config,
    ui::{
        commands::AuxiliaryWindow,
        windows::{
            AboutWindow, AutoSplitterWindow, LayoutEditorWindow, MainWindow, SettingsWindow,
            SettingsWindowInputs, SplitsEditorWindow, SplitsEditorWindowUiInputs,
        },
    },
};

impl LiveSplitOne {
    pub fn open_auxiliary_window(&mut self, window: AuxiliaryWindow) {
        match window {
            AuxiliaryWindow::AutoSplitter => self.open_auto_splitter_settings(),
            AuxiliaryWindow::SplitsEditor => self.open_splits_editor(),
            AuxiliaryWindow::LayoutEditor => self.open_layout_editor(),
            AuxiliaryWindow::Settings => self.open_settings(),
            AuxiliaryWindow::About => self.open_about(),
        }
    }

    fn open_auto_splitter_settings(&mut self) {
        if self.windows.auto_splitter().is_some() {
            return;
        }
        if let Some(editor) = self.windows.splits_editor_mut() {
            editor.show_auto_splitter();
            return;
        }

        let Some(main) = self.windows.main() else {
            return;
        };
        let runtime = main.auto_splitting_runtime();
        if let Some(path) = runtime.loaded_path() {
            self.windows.auto_splitter = Some(AutoSplitterWindow::new(
                runtime,
                path,
                self.ui_state.language.reader(),
                self.ui_state.appearance.reader(),
                self.controls.clone(),
            ));
            self.sync_main_window_dialog_state();
        } else {
            // Installation edits the game's module selection. Reuse the idle
            // editor for setup; an in-flight start still wins under the timer lock.
            self.open_splits_editor();
            if let Some(editor) = self.windows.splits_editor_mut() {
                editor.show_auto_splitter();
            }
        }
    }

    fn open_splits_editor(&mut self) {
        if self.windows.splits_editor().is_some() || self.windows.auto_splitter().is_some() {
            return;
        }

        let Some(main) = self.windows.main() else {
            return;
        };
        let Some(session) = main.auto_splitter_command_sink().begin_splits_edit() else {
            return;
        };
        let auto_splitting_runtime = main.auto_splitting_runtime();
        let preparation = main.auto_splitter_preparation();
        self.set_main_window_hotkeys_suspended(true);

        self.windows.splits_editor = Some(
            SplitsEditorWindow::new(
                session,
                auto_splitting_runtime,
                self.config.clone(),
                preparation,
                SplitsEditorWindowUiInputs {
                    language: self.ui_state.language.reader(),
                    appearance: self.ui_state.appearance.reader(),
                    controls: self.controls.clone(),
                },
            )
            .with_speedrun_com_service(self.speedrun_com.clone()),
        );

        if let (Some(editor), Some(executor), Some(main)) = (
            &mut self.windows.splits_editor,
            &self.background,
            &mut self.windows.main,
        ) {
            main.suspend_auto_splitter_load();

            editor.enable_background(
                executor.clone(),
                main.auto_splitter_command_sink(),
                main.catalog_service(),
            );
        }

        self.sync_main_window_dialog_state();
    }

    fn open_layout_editor(&mut self) {
        if self.windows.layout_editor().is_some() {
            return;
        }

        self.set_main_window_hotkeys_suspended(true);
        let timer = self
            .windows
            .main()
            .expect("layout editor should only open while the main window exists")
            .shared_timer();
        self.windows.layout_editor = Some(LayoutEditorWindow::new(
            self.shared_layout.clone(),
            timer,
            self.fonts.clone(),
            self.ui_state.language.reader(),
            self.ui_state.appearance.reader(),
            &self.controls,
        ));
        self.sync_main_window_dialog_state();
    }

    fn open_settings(&mut self) {
        if self.windows.settings().is_some() {
            return;
        }

        let inputs = SettingsWindowInputs {
            automatic_language: self.ui_state.automatic_language.clone(),
            appearance: self.ui_state.appearance.reader(),
            hotkey_display_resolver: self.windows.main().map(MainWindow::hotkey_display_resolver),
            hotkey_permission_help: self
                .windows
                .main()
                .and_then(MainWindow::hotkey_permission_help),
        };

        self.set_main_window_hotkeys_suspended(true);
        // The configuration's borrow ends before any widget is built.
        let opening = self.config.read(Config::settings_preferences);
        self.windows.settings = Some(SettingsWindow::new(opening, inputs, &self.controls));

        self.sync_main_window_dialog_state();
    }

    fn open_about(&mut self) {
        if self.windows.about().is_some() {
            return;
        }

        self.set_main_window_hotkeys_suspended(true);
        self.windows.about = Some(AboutWindow::new(
            self.ui_state.language.reader(),
            self.ui_state.appearance.reader(),
            self.controls.popups.clone(),
            self.controls.rich_clipboard.clone(),
            self.background.as_ref(),
        ));
        self.sync_main_window_dialog_state();
    }
}
