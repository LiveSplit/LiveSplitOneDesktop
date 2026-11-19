//! Owns application storage, construction and the public startup entry point.
//! Private child impls own the preference, workflow, command, window
//! and framework-adapter responsibilities. Callers run this shell on the UI thread;
//! dependency wiring, field/drop order and the explicit logical ownership maps
//! determine startup, close ordering and propagation between live windows.

use crate::{
    appearance::ThemePreference,
    auto_splitter_catalog::PreparationGate,
    cleaning_workflow::CleaningPrompt,
    config::{Config, SharedConfig},
    hotkey,
    localization::{self, AutomaticLanguage, LiveLanguage},
    shared_layout::SharedLayout,
    timer_command_sink::{
        MainWindowCommandBlocker, MainWindowCommandSink, PendingMainWindowCommandQueue,
    },
    windows::{
        AboutWindow, AutoSplitterWindow, EditorControls, FIRST_DIALOG_WINDOW_KEY_RAW,
        LayoutEditorWindow, MAIN_WINDOW_KEY, MainWindow, MainWindowLanguageInputs,
        MessageDialogKind, SettingsWindow, SplitsEditorWindow,
    },
};
use livesplit_core::{HotkeySystem, Lang, Timer, hotkey::Result as HotkeyResult};
use livesplit_gui::{
    GuiResult, PendingQuit, PopupCommandQueue, RichClipboard, WindowKey, WindowTheme, diagnostics,
    run_application,
    text_input::TextInputContextMenuLabelsHandle,
    theme::{CaretWidth, Contrast, LiveAppearance, Motion},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    vec::IntoIter,
};

mod bootstrap;
mod callbacks;
mod cleaning;
mod commands;
mod dialog_links;
mod dialogs;
mod documents;
mod file_choices;
mod menu_bar;
mod preferences;
mod quit;
mod window_dispatch;
mod window_lifecycle;
mod workflow;

#[cfg(test)]
mod auto_splitter_tests;
#[cfg(test)]
mod context_menu_tests;
#[cfg(test)]
mod frame_tests;
#[cfg(test)]
mod input_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

pub fn run() -> GuiResult<()> {
    // One admission domain covers startup and every editor using the same
    // managed installation directory. Reopened editors receive clones.
    let popup_commands = PopupCommandQueue::new();
    let bootstrap = AppBootstrap::load();

    let app = LiveSplitOne::new(
        bootstrap,
        PreparationGate::new(),
        popup_commands.producer(),
        Config::configure_hotkeys,
    );

    let text_input_menu_labels = app.ui_state.text_input_menu_labels.clone();
    let appearance = app.ui_state.appearance.reader();
    run_application(app, text_input_menu_labels, appearance, popup_commands)
}

// Each application owns its live selection, including previews that have not
// been persisted. Native window definitions read this state directly; language
// and paint appearance are published before the window refresh callbacks.
struct AppUiState {
    // Keep clipboard ownership alive across editor replacement on X11/Wayland.
    rich_clipboard: RichClipboard,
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
    config_recovery_path: Option<PathBuf>,
    ui_state: AppUiState,
    timer: Timer,
    shared_layout: SharedLayout,
    hotkey_blocker: MainWindowCommandBlocker,
    pending_main_window_commands: PendingMainWindowCommandQueue,
}

struct LiveSplitOne {
    menu_bar: menu_bar::Cache,
    dialog_links: dialog_links::Pending,
    background: Option<livesplit_gui::BackgroundExecutor>,
    speedrun_com: crate::speedrun_com::Service,
    config: SharedConfig,
    ui_state: AppUiState,
    shared_layout: SharedLayout,
    hotkey_blocker: MainWindowCommandBlocker,
    pending_main_window_commands: PendingMainWindowCommandQueue,
    window_owner: HashMap<WindowKey, WindowKey>,
    owned_windows: HashMap<WindowKey, Vec<WindowKey>>,
    main_window: Option<MainWindow>,
    splits_editor: Option<SplitsEditorWindow>,
    auto_splitter_settings: Option<AutoSplitterWindow>,
    layout_editor: Option<LayoutEditorWindow>,
    settings_window: Option<SettingsWindow>,
    about_window: Option<AboutWindow>,
    dialogs: HashMap<WindowKey, Box<dyn window_dispatch::RoutedWindow>>,
    // Every open window's host for native modals, such as file choosers.
    modal_hosts: HashMap<WindowKey, livesplit_gui::NativeModalHost>,
    // The file chooser that is open, if any, and what its answer continues.
    file_choice: Option<file_choices::FileChoiceInProgress>,
    // Only run-changing workflow questions conflict with another reset request.
    // Editor dialogs and layout-only workflows do not gate auto splitters.
    workflow_dialogs: HashSet<WindowKey>,
    // Coalesce native/menu requests while one quit confirmation is pending.
    // This observes the result only; dialog continuations own completion, so
    // dismissing the last one cancels without retaining a request cycle.
    pending_quit: Option<PendingQuit>,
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
    fonts: Option<livesplit_gui::FontContext>,
    controls: EditorControls,
}

impl LiveSplitOne {
    fn new(
        bootstrap: AppBootstrap,
        preparation: PreparationGate,
        popups: livesplit_gui::PopupCommandProducer,
        initialize_hotkeys: impl FnOnce(
            &Config,
            MainWindowCommandSink,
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
            speedrun_com: crate::speedrun_com::Service::default(),
            menu_bar: menu_bar::Cache::default(),
            dialog_links: dialog_links::Pending::default(),
            config: bootstrap.config.clone(),
            ui_state: bootstrap.ui_state,
            shared_layout: bootstrap.shared_layout.clone(),
            hotkey_blocker: bootstrap.hotkey_blocker.clone(),
            pending_main_window_commands: bootstrap.pending_main_window_commands.clone(),
            window_owner: HashMap::new(),
            owned_windows: HashMap::new(),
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
                hotkey::failure_description(&error, app.ui_state.language.get()),
                MessageDialogKind::Info,
            );
        }

        app
    }
}
