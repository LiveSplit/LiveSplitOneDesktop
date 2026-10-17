//! Owns application storage, construction and the public startup entry point.
//! Private child impls retain the existing preference, workflow, command, window
//! and framework-adapter responsibilities. Callers run this shell on the UI thread;
//! dependency wiring, field/drop order and the explicit logical ownership maps stay
//! unchanged while later phases redesign services and lifecycle contracts.

use std::collections::HashMap;

use livesplit_core::{Lang, Timer};
use livesplit_gui::{GuiResult, WindowKey, run_application, winit::window::Theme};

use crate::{
    appearance::ThemePreference,
    config::SharedConfig,
    shared_layout::SharedLayout,
    timer_command_sink::{MainWindowCommandBlocker, PendingMainWindowCommandQueue},
    windows::{
        AboutWindow, FIRST_DIALOG_WINDOW_KEY_RAW, LayoutEditorWindow, MainWindow, SettingsWindow,
        SplitsEditorWindow, SumOfBestCleaningState, WindowWidget,
    },
};

mod bootstrap;
mod callbacks;
mod cleaning;
mod commands;
mod dialogs;
mod preferences;
mod window_lifecycle;
mod workflow;

pub fn run() -> GuiResult<()> {
    run_application(LiveSplitOne::new())
}

// AppUiState is the explicit application-owned boundary for the UI preferences
// that still need to be mirrored into the current process-wide localization and
// theme singletons. The globals remain for now, but callers no longer reach for
// them ad hoc throughout the app shell.
struct AppUiState {
    selected_language: Option<Lang>,
    selected_theme: ThemePreference,
    system_theme: Option<Theme>,
    startup_hardware_acceleration: bool,
}

// AppBootstrap keeps startup sequencing in one place: load config, derive the
// UI state, apply that state to the current process globals, then construct the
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
    dialogs: HashMap<WindowKey, Box<dyn WindowWidget>>,
    sum_of_best_cleaning: Option<SumOfBestCleaningState>,
    global_redraw_requested: bool,
    next_dialog_key: u64,
}

impl LiveSplitOne {
    fn new() -> Self {
        let bootstrap = AppBootstrap::load();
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
            )),
            splits_editor: None,
            layout_editor: None,
            settings_window: None,
            about_window: None,
            dialogs: HashMap::new(),
            sum_of_best_cleaning: None,
            global_redraw_requested: false,
            next_dialog_key: FIRST_DIALOG_WINDOW_KEY_RAW,
        }
    }
}
