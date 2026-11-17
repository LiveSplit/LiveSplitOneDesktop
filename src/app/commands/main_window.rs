//! Opens requested auxiliary content and starts main-window workflows.
//! Persistence/timer operations remain with their existing workflow helpers and
//! windows. Callers run on the UI thread and suspend hotkeys before taking
//! snapshots or constructing content. Background wiring precedes publication of
//! the final auxiliary-window/topmost state; requested windows remain singletons.

use crate::{
    app::{
        LiveSplitOne,
        file_choices::{FileFollowUp, FilePurpose},
    },
    config::Config,
    window_commands::{AuxiliaryWindow, MainWindowCommand},
    windows::{
        AboutWindow, LayoutEditorWindow, MAIN_WINDOW_KEY, MainWindow, SettingsWindow,
        SettingsWindowLanguageInputs, SettingsWindowThemeInputs, SplitsEditorWindow,
        SplitsEditorWindowUiInputs,
    },
};

impl LiveSplitOne {
    pub fn handle_main_window_command(&mut self, command: MainWindowCommand) {
        match command {
            MainWindowCommand::OpenWindow(window) => match window {
                AuxiliaryWindow::SplitsEditor => self.open_splits_editor(),
                AuxiliaryWindow::LayoutEditor => self.open_layout_editor(),
                AuxiliaryWindow::Settings => self.open_settings(),
                AuxiliaryWindow::About => self.open_about(),
            },
            MainWindowCommand::BeginWorkflow(workflow) => self.begin_main_window_workflow(workflow),
            MainWindowCommand::OpenKnown(kind, path) => self.open_known_document(kind, path),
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

    fn open_splits_editor(&mut self) {
        if self.splits_editor.is_none() {
            // Unregister global hooks before taking the draft. The hotkey-only
            // producer gate also rejects callbacks already waiting for the
            // timer lock; auto splitters keep their normal command path.
            self.set_main_window_hotkeys_suspended(true);
            let (run, auto_splitter_path, auto_splitting_runtime, timer, preparation) = self
                .main_window
                .as_ref()
                .map(|main_window| {
                    (
                        main_window.current_run(),
                        main_window.current_auto_splitter_path(),
                        main_window.auto_splitting_runtime(),
                        main_window.shared_timer(),
                        main_window.auto_splitter_preparation(),
                    )
                })
                .expect("main window should provide the current run");

            self.splits_editor = Some(
                SplitsEditorWindow::new(
                    run,
                    auto_splitter_path,
                    auto_splitting_runtime,
                    timer,
                    self.config.clone(),
                    preparation,
                    SplitsEditorWindowUiInputs {
                        language: self.ui_state.language.reader(),
                        appearance: self.ui_state.appearance.reader(),
                        popups: self.popups.clone(),
                        clipboard: self.ui_state.rich_clipboard.clone(),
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
    }

    fn open_layout_editor(&mut self) {
        if self.layout_editor.is_none() {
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
                &self.popups,
            ));
            self.sync_main_window_dialog_state();
        }
    }

    fn open_settings(&mut self) {
        let permission_help = self
            .main_window
            .as_ref()
            .and_then(MainWindow::hotkey_permission_help);
        let hotkey_display_resolver = self
            .main_window
            .as_ref()
            .map(MainWindow::hotkey_display_resolver);

        if self.settings_window.is_none() {
            self.set_main_window_hotkeys_suspended(true);

            self.settings_window = Some(
                SettingsWindow::new(
                    self.config.read(Config::hotkeys),
                    SettingsWindowLanguageInputs {
                        selected: self.config.read(Config::selected_language),
                        automatic: self.ui_state.automatic_language.clone(),
                    },
                    SettingsWindowThemeInputs {
                        selected: self.config.read(Config::selected_theme),
                        appearance: self.ui_state.appearance.reader(),
                    },
                    self.config.read(Config::always_on_top),
                    self.config.read(Config::save_on_reset),
                    self.config.read(Config::hardware_acceleration),
                    hotkey_display_resolver.clone(),
                    &self.popups,
                )
                .with_hotkey_permission_help(permission_help)
                .with_startup_hardware_acceleration(self.ui_state.startup_hardware_acceleration)
                .with_the_run_settings(self.config.read(Config::the_run_settings))
                .with_speedrun_com(self.config.read(Config::speedrun_com_enabled)),
            );

            self.sync_main_window_dialog_state();
        }
    }

    fn open_about(&mut self) {
        if self.about_window.is_none() {
            self.set_main_window_hotkeys_suspended(true);
            self.about_window = Some(AboutWindow::new(
                self.ui_state.language.reader(),
                self.ui_state.appearance.reader(),
            ));
            self.sync_main_window_dialog_state();
        }
    }
}
