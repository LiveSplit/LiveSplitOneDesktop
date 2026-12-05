//! Applies the main window's commands: opening the auxiliary windows and
//! starting main window workflows, such as reset, opening splits or exit,
//! which may ask to save first.
//!
//! Each auxiliary window exists at most once, so opening one that is already
//! open does nothing. The editors, Settings and About suspend the main
//! window's global hotkeys before they are created; the auto splitter
//! settings suspend them only while focused. Every opener publishes the
//! resulting hotkey and always-on-top state last, once the window is set up.

use crate::{
    app::{
        LiveSplitOne,
        operations::file_choices::{FileFollowUp, FilePurpose},
    },
    storage::config::Config,
    ui::{
        commands::{AuxiliaryWindow, MainWindowCommand},
        windows::{
            AboutWindow, AutoSplitterWindow, LayoutEditorWindow, MAIN_WINDOW_KEY, MainWindow,
            SettingsWindow, SettingsWindowInputs, SplitsEditorWindow, SplitsEditorWindowUiInputs,
        },
    },
};

impl LiveSplitOne {
    pub fn handle_main_window_command(&mut self, command: MainWindowCommand) {
        match command {
            MainWindowCommand::OpenWindow(window) => match window {
                AuxiliaryWindow::AutoSplitter => self.open_auto_splitter_settings(),
                AuxiliaryWindow::SplitsEditor => self.open_splits_editor(),
                AuxiliaryWindow::LayoutEditor => self.open_layout_editor(),
                AuxiliaryWindow::Settings => self.open_settings(),
                AuxiliaryWindow::About => self.open_about(),
            },
            MainWindowCommand::BeginWorkflow(workflow) => self.begin_main_window_workflow(workflow),
            MainWindowCommand::OpenKnown(kind, path) => self.open_document(kind, path),
            MainWindowCommand::ChooseFile(chooser, file) => self.begin_file_choice(
                MAIN_WINDOW_KEY,
                chooser,
                FilePurpose::Main(file, FileFollowUp::Nothing),
            ),
            MainWindowCommand::OpenMessageDialog {
                title,
                description,
                kind,
            } => {
                self.open_message_dialog(MAIN_WINDOW_KEY, title, description, kind);
            }
        }
    }

    fn open_auto_splitter_settings(&mut self) {
        if self.auto_splitter_settings.is_some() {
            return;
        }
        if let Some(editor) = &mut self.splits_editor {
            editor.show_auto_splitter();
            return;
        }

        let Some(main) = &self.main_window else {
            return;
        };
        let runtime = main.auto_splitting_runtime();
        if let Some(path) = runtime.loaded_path() {
            self.auto_splitter_settings = Some(AutoSplitterWindow::new(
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
            if let Some(editor) = &mut self.splits_editor {
                editor.show_auto_splitter();
            }
        }
    }

    fn open_splits_editor(&mut self) {
        if self.splits_editor.is_some() || self.auto_splitter_settings.is_some() {
            return;
        }

        let Some(main) = self.main_window.as_ref() else {
            return;
        };
        let Some(session) = main.auto_splitter_command_sink().begin_splits_edit() else {
            return;
        };
        let auto_splitting_runtime = main.auto_splitting_runtime();
        let preparation = main.auto_splitter_preparation();
        self.set_main_window_hotkeys_suspended(true);

        self.splits_editor = Some(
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
            &mut self.splits_editor,
            &self.background,
            &mut self.main_window,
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
        if self.layout_editor.is_some() {
            return;
        }

        self.set_main_window_hotkeys_suspended(true);
        let timer = self
            .main_window
            .as_ref()
            .expect("layout editor should only open while the main window exists")
            .shared_timer();
        self.layout_editor = Some(LayoutEditorWindow::new(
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
        if self.settings_window.is_some() {
            return;
        }

        let inputs = SettingsWindowInputs {
            automatic_language: self.ui_state.automatic_language.clone(),
            appearance: self.ui_state.appearance.reader(),
            hotkey_display_resolver: self
                .main_window
                .as_ref()
                .map(MainWindow::hotkey_display_resolver),
            hotkey_permission_help: self
                .main_window
                .as_ref()
                .and_then(MainWindow::hotkey_permission_help),
        };
        self.set_main_window_hotkeys_suspended(true);
        // The configuration's borrow ends before any widget is built.
        let opening = self.config.read(Config::settings_preferences);
        self.settings_window = Some(SettingsWindow::new(opening, inputs, &self.controls));

        self.sync_main_window_dialog_state();
    }

    fn open_about(&mut self) {
        if self.about_window.is_some() {
            return;
        }

        self.set_main_window_hotkeys_suspended(true);
        self.about_window = Some(AboutWindow::new(
            self.ui_state.language.reader(),
            self.ui_state.appearance.reader(),
            self.controls.popups.clone(),
            self.controls.rich_clipboard.clone(),
            self.background.as_ref(),
        ));
        self.sync_main_window_dialog_state();
    }
}
