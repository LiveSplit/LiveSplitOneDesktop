//! Application state for tests that construct their windows individually. The
//! config and window registry belong to each fixture, including its previewed
//! language, preferences and dialog ownership.
use crate::{
    app::{AppUiState, LiveSplitOne, windows::Registry},
    layout::shared::SharedLayout,
    localization,
    storage::config::{Config, SharedConfig},
    timer::commands::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
    ui::{
        editor_controls::EditorControls,
        windows::{
            MAIN_WINDOW_KEY, MessageDialogKind, MessageDialogWindow, SplitsEditorWindowUiInputs,
        },
    },
};
use livesplit_core::{Lang, Layout};
use livesplit_gui::WindowKey;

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
        windows: Registry::new(None),
        pending: Default::default(),
        global_redraw_requested: false,
        fonts: None,
        controls: EditorControls::for_tests(),
    }
}

/// Add an empty message dialog. It names the main window as its owner,
/// but a windowless application has no main window, so no ownership is
/// recorded for it.
pub fn add_dialog(app: &mut LiveSplitOne) -> WindowKey {
    let language = app.ui_state.language.reader();
    let appearance = app.ui_state.appearance.reader();

    app.windows.insert_unowned_dialog(|key| {
        Box::new(MessageDialogWindow::message(
            key,
            MAIN_WINDOW_KEY,
            String::new(),
            String::new(),
            MessageDialogKind::Info,
            language,
            appearance,
        ))
    })
}

#[track_caller]
pub fn open_editor(app: &mut LiveSplitOne, run: livesplit_core::Run) {
    use crate::{
        integrations::auto_splitter_catalog::PreparationGate, ui::windows::SplitsEditorWindow,
    };
    use livesplit_core::auto_splitting;
    use std::sync::Arc;

    app.windows.set_splits_editor(SplitsEditorWindow::new(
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
