//! Application state for tests that construct their windows individually. The
//! config and window registry belong to each fixture, including its previewed
//! language, preferences and dialog ownership.
use crate::{
    app::{AppUiState, LiveSplitOne},
    layout::shared::SharedLayout,
    localization,
    storage::config::{Config, SharedConfig},
    timer::commands::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
    ui::{
        editor_controls::EditorControls,
        windows::{
            FIRST_DIALOG_WINDOW_KEY_RAW, MAIN_WINDOW_KEY, MessageDialogKind, MessageDialogWindow,
            SplitsEditorWindowUiInputs,
        },
    },
};
use livesplit_core::{Lang, Layout};
use livesplit_gui::WindowKey;
use std::collections::{HashMap, HashSet};

pub fn application(config: Config) -> LiveSplitOne {
    let ui_state = AppUiState::from_config(
        &config,
        localization::AutomaticLanguage::new(|| Lang::English),
    );

    let shared_layout = SharedLayout::new(Layout::default(), config.main_window_size());
    let shared_config = SharedConfig::default();
    shared_config.update(|stored| *stored = config);
    LiveSplitOne {
        menu_bar: Default::default(),
        dialog_links: Default::default(),
        background: None,
        speedrun_com: crate::integrations::speedrun_com::Service::default(),
        config: shared_config,
        ui_state,
        shared_layout,
        hotkey_blocker: MainWindowCommandBlocker::default(),
        pending_main_window_commands: PendingMainWindowCommandQueue::default(),
        window_owner: HashMap::new(),
        owned_windows: HashMap::new(),
        main_window: None,
        splits_editor: None,
        auto_splitter_settings: None,
        layout_editor: None,
        settings_window: None,
        about_window: None,
        dialogs: HashMap::new(),
        modal_hosts: HashMap::new(),
        file_choice: None,
        workflow_dialogs: HashSet::new(),
        pending_quit: None,
        restart: Default::default(),
        pending_documents: Default::default(),
        sum_of_best_cleaning: None,
        global_redraw_requested: false,
        next_dialog_key: FIRST_DIALOG_WINDOW_KEY_RAW,
        fonts: None,
        controls: EditorControls::for_tests(),
    }
}

pub fn add_dialog(app: &mut LiveSplitOne) -> WindowKey {
    let key = WindowKey::new(app.next_dialog_key);
    app.next_dialog_key += 1;

    let dialog = MessageDialogWindow::message(
        key,
        MAIN_WINDOW_KEY,
        String::new(),
        String::new(),
        MessageDialogKind::Info,
        app.ui_state.language.reader(),
        app.ui_state.appearance.reader(),
    );

    app.dialogs.insert(key, Box::new(dialog));
    key
}

#[track_caller]
pub fn open_editor(app: &mut LiveSplitOne, run: livesplit_core::Run) {
    use crate::{
        integrations::auto_splitter_catalog::PreparationGate, ui::windows::SplitsEditorWindow,
    };
    use livesplit_core::auto_splitting;
    use std::sync::Arc;

    app.splits_editor = Some(SplitsEditorWindow::new(
        run.into(),
        Arc::new(auto_splitting::Runtime::new()),
        app.config.clone(),
        PreparationGate::new(),
        SplitsEditorWindowUiInputs {
            controls: EditorControls::for_tests(),
            language: app.ui_state.language.reader(),
            appearance: app.ui_state.appearance.reader(),
        },
    ));
}
