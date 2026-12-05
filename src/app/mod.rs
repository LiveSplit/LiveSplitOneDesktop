//! The application: its configuration, its windows and the operations that
//! run between them, and `run`, which starts it.
//!
//! `LiveSplitOne` holds the state and child modules implement it by
//! responsibility. `bootstrap` loads what startup needs, `callbacks` answers
//! the GUI runtime, `commands` applies what windows ask for, `preferences`
//! publishes language and appearance, `windows` opens, looks up and closes
//! windows, `operations` carries out multi-step operations such as saving
//! before quitting, and `menu` builds the menu bar. All of it runs on the UI
//! thread.

mod bootstrap;
mod callbacks;
mod commands;
mod menu;
mod operations;
mod preferences;
mod windows;

#[cfg(test)]
mod tests;

use crate::{
    integrations::{auto_splitter_catalog::PreparationGate, speedrun_com},
    layout::shared::SharedLayout,
    localization::{self, AutomaticLanguage, LiveLanguage},
    platform::capabilities::HARDWARE_ACCELERATION_RELAUNCH,
    storage::config::{SharedConfig, appearance::ThemePreference},
    timer::commands::{
        MainWindowCommandBlocker, MainWindowCommandSink, PendingMainWindowCommandQueue,
    },
    ui::{
        editor_controls::EditorControls,
        windows::{
            AboutWindow, AutoSplitterWindow, FIRST_DIALOG_WINDOW_KEY_RAW, LayoutEditorWindow,
            MAIN_WINDOW_KEY, MainWindow, MainWindowLanguageInputs, MessageDialogKind,
            SettingsWindow, SplitsEditorWindow,
        },
    },
    workflows::cleaning::CleaningPrompt,
};
use livesplit_core::{HotkeyConfig, HotkeySystem, Lang, Timer, hotkey::Result as HotkeyResult};
use livesplit_gui::{
    BackgroundExecutor, FontContext, GuiResult, NativeModalHost, PendingQuit, PopupCommandProducer,
    PopupCommandQueue, WindowKey, WindowTheme, diagnostics, run_application,
    text_input::TextInputContextMenuLabelsHandle,
    theme::{CaretWidth, Contrast, LiveAppearance, Motion, TextScale},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    vec::IntoIter,
};

pub fn run() -> GuiResult<()> {
    // One admission domain covers startup and every editor using the same
    // managed installation directory. Reopened editors receive clones.
    let popup_commands = PopupCommandQueue::new();
    let bootstrap = AppBootstrap::load();

    let app = LiveSplitOne::new(
        bootstrap,
        PreparationGate::new(),
        popup_commands.producer(),
        HotkeySystem::with_config,
    );

    let text_input_menu_labels = app.ui_state.text_input_menu_labels.clone();
    let appearance = app.ui_state.appearance.reader();
    let restart = app.restart.clone();
    let language = app.ui_state.language.reader();
    run_application(app, text_input_menu_labels, appearance, popup_commands)?;

    // The new instance registers the same global hotkeys. Start it only after
    // the runner, its main window and its background workers have been dropped.
    if restart.take_approved()
        && let Some(relaunch) = HARDWARE_ACCELERATION_RELAUNCH
    {
        relaunch(localization::resolve(
            localization::Label::RestartFailed,
            language.get(),
        ))?;
    }
    Ok(())
}

// Each application owns its live selection, including previews that have not
// been persisted. Native window definitions read this state directly; language
// and paint appearance are published before the window refresh callbacks.
struct AppUiState {
    selected_language: Option<Lang>,
    // Derived live view; only this preference owner can publish. Window readers
    // never write preferences or keep the application alive through a cycle.
    language: LiveLanguage,
    automatic_language: AutomaticLanguage,
    selected_theme: ThemePreference,
    system_theme: Option<WindowTheme>,
    motion: Motion,
    contrast: Contrast,
    caret_width: CaretWidth,
    text_scale: TextScale,
    startup_hardware_acceleration: bool,
    // A failed write still changes the session config. Advance this baseline
    // only on success so a retry can offer the restart exactly once.
    saved_hardware_acceleration: bool,
    text_input_menu_labels: TextInputContextMenuLabelsHandle,
    // Only this preference owner publishes. Runtime readers retain the derived
    // value without retaining the application or its window resources.
    appearance: LiveAppearance,
}

// AppBootstrap keeps startup sequencing in one place: load config, derive the
// UI state, publish the derived UI readers, then construct the
// timer and layout from the persisted configuration.
struct AppBootstrap {
    config: SharedConfig,
    config_recovery_path: Option<PathBuf>,
    ui_state: AppUiState,
    timer: Timer,
    shared_layout: SharedLayout,
    hotkey_blocker: MainWindowCommandBlocker,
    pending_main_window_commands: PendingMainWindowCommandQueue,
}

struct LiveSplitOne {
    menu_bar: menu::Cache,
    dialog_links: windows::links::Pending,
    background: Option<BackgroundExecutor>,
    speedrun_com: speedrun_com::Service,
    config: SharedConfig,
    ui_state: AppUiState,
    shared_layout: SharedLayout,
    hotkey_blocker: MainWindowCommandBlocker,
    pending_main_window_commands: PendingMainWindowCommandQueue,
    ownership: windows::ownership::Tree,
    main_window: Option<MainWindow>,
    splits_editor: Option<SplitsEditorWindow>,
    auto_splitter_settings: Option<AutoSplitterWindow>,
    layout_editor: Option<LayoutEditorWindow>,
    settings_window: Option<SettingsWindow>,
    about_window: Option<AboutWindow>,
    dialogs: HashMap<WindowKey, Box<dyn windows::dispatch::RoutedWindow>>,
    // Every open window's host for native modals, such as file choosers.
    modal_hosts: HashMap<WindowKey, NativeModalHost>,
    // The file chooser that is open, if any, and what its answer continues.
    file_choice: Option<operations::file_choices::FileChoiceInProgress>,
    // Only run-changing workflow questions conflict with another reset request.
    // Editor dialogs and layout-only workflows do not gate auto splitters.
    workflow_dialogs: HashSet<WindowKey>,
    // Coalesce native/menu requests while one quit confirmation is pending.
    // This observes the result only; dialog continuations own completion, so
    // dismissing the last one cancels without retaining a request cycle.
    pending_quit: Option<PendingQuit>,
    restart: operations::quit::RestartAfterQuit,
    // Incoming batches wait for auxiliary content to close. An active workflow
    // owns its remaining paths, so cancelling it discards only that batch.
    pending_documents: VecDeque<IntoIter<PathBuf>>,
    // Stored only while a real question awaits its response. The prompt owns
    // its replay position and token; dropping it cancels future cleaning work.
    sum_of_best_cleaning: Option<CleaningPrompt>,
    global_redraw_requested: bool,
    next_dialog_key: u64,
    // Unavailable during application construction; the runtime supplies its
    // validated font context before window callbacks. Clones stay on the UI thread.
    fonts: Option<FontContext>,
    controls: EditorControls,
}

impl LiveSplitOne {
    fn new(
        bootstrap: AppBootstrap,
        preparation: PreparationGate,
        popups: PopupCommandProducer,
        initialize_hotkeys: impl FnOnce(
            MainWindowCommandSink,
            HotkeyConfig,
        ) -> HotkeyResult<HotkeySystem<MainWindowCommandSink>>,
    ) -> Self {
        let language = bootstrap.ui_state.language.reader();
        let automatic_language = bootstrap.ui_state.automatic_language.clone();

        let (main_window, hotkey_error) = MainWindow::new(
            bootstrap.shared_layout.clone(),
            bootstrap.timer,
            bootstrap.config.clone(),
            bootstrap.hotkey_blocker.clone(),
            bootstrap.pending_main_window_commands.clone(),
            preparation,
            MainWindowLanguageInputs {
                live: language,
                automatic: automatic_language,
            },
            &popups,
            initialize_hotkeys,
        );

        let mut app = Self {
            background: None,
            speedrun_com: speedrun_com::Service::default(),
            menu_bar: menu::Cache::default(),
            dialog_links: windows::links::Pending::default(),
            config: bootstrap.config.clone(),
            ui_state: bootstrap.ui_state,
            shared_layout: bootstrap.shared_layout.clone(),
            hotkey_blocker: bootstrap.hotkey_blocker.clone(),
            pending_main_window_commands: bootstrap.pending_main_window_commands.clone(),
            ownership: windows::ownership::Tree::default(),
            main_window: Some(main_window),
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
            pending_documents: VecDeque::new(),
            sum_of_best_cleaning: None,
            global_redraw_requested: false,
            next_dialog_key: FIRST_DIALOG_WINDOW_KEY_RAW,
            fonts: None,
            controls: EditorControls::new(popups),
        };

        if let Some(path) = bootstrap.config_recovery_path {
            // The timer is already usable with defaults. Keep recovery visible
            // through ordinary owned content without exposing parser output,
            // which can contain private preference values.
            app.open_message_dialog(
                MAIN_WINDOW_KEY,
                app.ui_state
                    .resolve(localization::Label::LoadSettingsFailedTitle)
                    .to_owned(),
                format!(
                    "{}\n\n{}\n\n{}",
                    app.ui_state
                        .resolve(localization::Label::LoadSettingsFailedDescription),
                    app.ui_state
                        .resolve(localization::Label::SettingsRecoveryRequired),
                    path.display()
                ),
                MessageDialogKind::Info,
            );
        }

        if let Some(error) = hotkey_error {
            // The main content already exists. Its ordinary owned dialog can
            // explain the degraded capability without aborting startup or
            // leaving a native dialog outside application lifetime management.
            diagnostics::report(format_args!("Global hotkeys unavailable: {error}"));

            app.open_message_dialog(
                MAIN_WINDOW_KEY,
                app.ui_state
                    .resolve(localization::Label::HotkeysUnavailableTitle)
                    .to_owned(),
                localization::hotkeys::failure_description(&error, app.ui_state.language.get()),
                MessageDialogKind::Info,
            );
        }

        app
    }
}
