//! Owns application storage, construction and the public startup entry point.
//! Private child impls own the preference, workflow, command, window
//! and framework-adapter responsibilities. Callers run this shell on the UI thread;
//! dependency wiring, field/drop order and the explicit logical ownership maps
//! determine startup, close ordering and propagation between live windows.

use livesplit_gui::{
    PopupCommandQueue, text_input::TextInputContextMenuLabelsHandle, theme::LiveAppearance,
};
use std::collections::HashMap;

use livesplit_core::{Lang, Timer};
use livesplit_gui::{GuiResult, WindowKey, run_application, winit::window::Theme};

use crate::{
    appearance::ThemePreference,
    auto_splitter_catalog::PreparationGate,
    cleaning_workflow::CleaningPrompt,
    config::SharedConfig,
    localization::{AutomaticLanguage, LiveLanguage},
    shared_layout::SharedLayout,
    timer_command_sink::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
    windows::{
        AboutWindow, FIRST_DIALOG_WINDOW_KEY_RAW, LayoutEditorWindow, MainWindow,
        MainWindowLanguageInputs, SettingsWindow, SplitsEditorWindow,
    },
};

mod bootstrap;
mod callbacks;
mod cleaning;
mod commands;
mod dialogs;
mod preferences;
mod window_dispatch;
mod window_lifecycle;
mod workflow;

pub fn run() -> GuiResult<()> {
    // One admission domain covers startup and every editor using the same
    // managed installation directory. Reopened editors receive clones.
    let popup_commands = PopupCommandQueue::new();
    let app = LiveSplitOne::new(PreparationGate::new(), popup_commands.producer());
    let text_input_menu_labels = app.ui_state.text_input_menu_labels.clone();
    let appearance = app.ui_state.appearance.reader();
    run_application(app, text_input_menu_labels, appearance, popup_commands)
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
    system_theme: Option<Theme>,
    startup_hardware_acceleration: bool,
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
    ui_state: AppUiState,
    timer: Timer,
    shared_layout: SharedLayout,
    main_window_command_blocker: MainWindowCommandBlocker,
    pending_main_window_commands: PendingMainWindowCommandQueue,
}

struct LiveSplitOne {
    background: Option<livesplit_gui::BackgroundExecutor>,
    config: SharedConfig,
    ui_state: AppUiState,
    shared_layout: SharedLayout,
    main_window_command_blocker: MainWindowCommandBlocker,
    pending_main_window_commands: PendingMainWindowCommandQueue,
    window_owner: HashMap<WindowKey, WindowKey>,
    owned_windows: HashMap<WindowKey, Vec<WindowKey>>,
    main_window: Option<MainWindow>,
    splits_editor: Option<SplitsEditorWindow>,
    layout_editor: Option<LayoutEditorWindow>,
    settings_window: Option<SettingsWindow>,
    about_window: Option<AboutWindow>,
    dialogs: HashMap<WindowKey, Box<dyn window_dispatch::RoutedWindow>>,
    // Stored only while a real question awaits its response. The prompt owns
    // its replay position and token; dropping it cancels future cleaning work.
    sum_of_best_cleaning: Option<CleaningPrompt>,
    global_redraw_requested: bool,
    next_dialog_key: u64,
    // Unavailable during application construction; the runtime supplies its
    // validated font context before window callbacks. Clones stay on the UI thread.
    fonts: Option<livesplit_gui::FontContext>,
    popups: livesplit_gui::PopupCommandProducer,
}

impl LiveSplitOne {
    fn new(preparation: PreparationGate, popups: livesplit_gui::PopupCommandProducer) -> Self {
        let bootstrap = AppBootstrap::load();
        let language = bootstrap.ui_state.language.reader();
        let automatic_language = bootstrap.ui_state.automatic_language.clone();
        Self {
            background: None,
            config: bootstrap.config.clone(),
            ui_state: bootstrap.ui_state,
            shared_layout: bootstrap.shared_layout.clone(),
            main_window_command_blocker: bootstrap.main_window_command_blocker.clone(),
            pending_main_window_commands: bootstrap.pending_main_window_commands.clone(),
            window_owner: HashMap::new(),
            owned_windows: HashMap::new(),
            main_window: Some(MainWindow::new(
                bootstrap.shared_layout.clone(),
                bootstrap.timer,
                bootstrap.config.clone(),
                bootstrap.main_window_command_blocker.clone(),
                bootstrap.pending_main_window_commands.clone(),
                preparation,
                MainWindowLanguageInputs {
                    live: language,
                    automatic: automatic_language,
                },
                &popups,
            )),
            splits_editor: None,
            layout_editor: None,
            settings_window: None,
            about_window: None,
            dialogs: HashMap::new(),
            sum_of_best_cleaning: None,
            global_redraw_requested: false,
            next_dialog_key: FIRST_DIALOG_WINDOW_KEY_RAW,
            fonts: None,
            popups,
        }
    }
}
