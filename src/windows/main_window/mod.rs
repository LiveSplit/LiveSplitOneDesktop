//! Owns MainWindow's storage, construction and startup dependency wiring.
//! Menus, file workflows, timer actions, hotkeys, geometry and native callbacks
//! live in private implementation modules. Callers keep the window on the UI
//! thread and supply live/automatic language inputs plus the hotkey gate and command queue;
//! field order determines implicit resource teardown.

use crate::{
    application_menu,
    auto_splitter_catalog::{CatalogError, CatalogService, PreparationGate, PreparedAutoSplitter},
    config::{Config, SharedConfig},
    localization,
    platform::input::HotkeyFocus,
    scene_renderer::Renderer as SceneRenderer,
    shared_layout::SharedLayout,
    timer_command_sink::{
        MainWindowCommandBlocker, MainWindowCommandSink, PendingMainWindowCommandQueue,
    },
};
use livesplit_core::{
    HotkeySystem, Lang, SharedTimer, Timer, auto_splitting, hotkey, layout::LayoutState,
    settings::ImageCache,
};
use livesplit_gui::{
    FontContext, NativeModalHost, PopupSourceId, ResizeDirection,
    dpi::LogicalSize,
    graphics::Point,
    input::ModifiersState,
    widgets::{PopupMenuActionMap, PopupMenuEntry, PopupMenuHandle},
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
};

mod actions;
mod activity;
mod auto_splitter;
mod file_action;
mod files;

pub use file_action::{FileActionResult, finish_file_action};
mod geometry;
mod hotkeys;
mod menu;
mod scroll;
mod window;

type AutoSplitterLoad =
    livesplit_gui::BackgroundTask<Result<Option<PreparedAutoSplitter>, CatalogError>>;

/// Presentation follows live previews; saved rendering/default choices resolve
/// Automatic through the same application's independent observation cache.
pub struct MainWindowLanguageInputs {
    pub live: localization::LanguageHandle,
    pub automatic: localization::AutomaticLanguage,
}

pub struct MainWindow {
    background: Option<livesplit_gui::BackgroundExecutor>,
    catalog_service: CatalogService,
    auto_splitter_preparation: PreparationGate,
    auto_splitter_load: Option<AutoSplitterLoad>,
    catalog_warmup: Option<livesplit_gui::BackgroundTask<()>>,
    config: SharedConfig,
    shared_layout: SharedLayout,
    layout_state: LayoutState,
    timer: SharedTimer,
    command_sink: MainWindowCommandSink,
    hotkey_sink: MainWindowCommandSink,
    hotkey_blocker: MainWindowCommandBlocker,
    auto_splitting_runtime: Arc<auto_splitting::Runtime<MainWindowCommandSink>>,
    auto_splitter_path: Option<PathBuf>,
    // Native registration is optional: unavailable hooks must never prevent the
    // timer, its controls or the editors from starting.
    hotkey_system: Option<Arc<Mutex<HotkeySystem<MainWindowCommandSink>>>>,
    image_cache: ImageCache,
    renderer: SceneRenderer,
    // Published explicitly by rendering the last scene. Scheduling reads this
    // in constant time; external commands request a fresh scene through a wake.
    layout_animates: bool,
    split_scroll: scroll::SplitScroll,
    cursor_position: Option<Point>,
    resize_direction: Option<ResizeDirection>,
    modifiers: ModifiersState,
    hotkey_focus: HotkeyFocus,
    always_on_top_suspended: bool,
    /// Runs the timer's file dialogs once its native window exists.
    modal_host: Option<NativeModalHost>,
    suppress_focus_loss_from_context_menu: bool,
    context_menu: PopupMenuHandle,
    context_menu_actions: PopupMenuActionMap<application_menu::Command>,
    context_menu_source: PopupSourceId,
    initial_resize_sync_pending: bool,
    pending_programmatic_resize: Option<LogicalSize<f64>>,
    // Sizing can run outside drawing, so it retains the same validated font context
    // supplied by the runtime rather than consulting an ambient current runtime.
    fonts: Option<FontContext>,
    language: localization::LanguageHandle,
    automatic_language: localization::AutomaticLanguage,
    popups: livesplit_gui::PopupCommandProducer,
}

impl MainWindow {
    /// Resolve the saved selection, independently of a settings window's preview.
    fn configured_language(config: &Config, automatic: &localization::AutomaticLanguage) -> Lang {
        // Rendering, sizing and file/default operations have always followed the
        // persisted selection. Resolve through the originating application's
        // observation cache rather than introducing detection into configuration.
        automatic.resolve(config.selected_language())
    }

    // Keep the independent timer, command-admission and UI services typed at this
    // composition boundary rather than merging them into an unrelated context.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        shared_layout: SharedLayout,
        timer: Timer,
        config: SharedConfig,
        hotkey_blocker: MainWindowCommandBlocker,
        pending_commands: PendingMainWindowCommandQueue,
        preparation: PreparationGate,
        languages: MainWindowLanguageInputs,
        popups: &livesplit_gui::PopupCommandProducer,
        initialize_hotkeys: impl FnOnce(
            &Config,
            MainWindowCommandSink,
        ) -> hotkey::Result<HotkeySystem<MainWindowCommandSink>>,
    ) -> (Self, Option<hotkey::Error>) {
        let timer = Arc::new(RwLock::new(timer));

        let command_sink = MainWindowCommandSink::new(
            timer.clone(),
            pending_commands,
            MainWindowCommandBlocker::default(),
        );

        let hotkey_sink = command_sink.with_hotkey_blocker(hotkey_blocker.clone());
        // The main window already owns the live timer and the command sink that
        // routes timer mutations through the app's normal workflows. Keeping
        // the auto splitter runtime here lets it drive the exact same command
        // path as hotkeys and menus, including reset interception.
        let auto_splitting_runtime = Arc::new(auto_splitting::Runtime::new());
        let (hotkey_system, hotkey_error) =
            match config.read(|config| initialize_hotkeys(config, hotkey_sink.clone())) {
                Ok(system) => (Some(Arc::new(Mutex::new(system))), None),
                Err(error) => (None, Some(error)),
            };

        let window = Self {
            background: None,
            catalog_service: CatalogService::default(),
            auto_splitter_preparation: preparation,
            auto_splitter_load: None,
            catalog_warmup: None,
            config,
            shared_layout,
            layout_state: LayoutState::default(),
            timer,
            command_sink,
            hotkey_sink,
            hotkey_blocker,
            auto_splitting_runtime,
            auto_splitter_path: None,
            hotkey_system,
            image_cache: ImageCache::new(),
            renderer: SceneRenderer::new(),
            layout_animates: false,
            split_scroll: scroll::SplitScroll::default(),
            cursor_position: None,
            resize_direction: None,
            modifiers: ModifiersState::default(),
            hotkey_focus: HotkeyFocus::new(),
            always_on_top_suspended: false,
            modal_host: None,
            suppress_focus_loss_from_context_menu: false,
            context_menu: PopupMenuHandle::new(Vec::<PopupMenuEntry>::new()),
            context_menu_actions: PopupMenuActionMap::new(),
            context_menu_source: PopupSourceId::new(),
            initial_resize_sync_pending: true,
            pending_programmatic_resize: None,
            fonts: None,
            language: languages.live,
            automatic_language: languages.automatic,
            popups: popups.clone(),
        };

        (window, hotkey_error)
    }

    /// Resolve live presentation text without changing saved rendering/default policy.
    fn resolve(&self, label: localization::Label) -> &'static str {
        localization::resolve(label, self.language.get())
    }

    pub fn set_always_on_top_suspended(&mut self, suspended: bool) {
        // This is temporary dialog state, not a preference change. The window
        // definition keeps reading the current preference, so applying settings
        // during suspension also determines what is restored afterwards.
        self.always_on_top_suspended = suspended;
    }

    /// Supply the host the timer's file dialogs run through, once its native
    /// window exists.
    pub fn set_modal_host(&mut self, host: NativeModalHost) {
        self.modal_host = Some(host);
    }

    /// Supply the runtime's validated font context once, before window callbacks.
    pub fn set_fonts(&mut self, fonts: FontContext) {
        self.fonts = Some(fonts);
    }

    pub fn shared_timer(&self) -> SharedTimer {
        // Other windows occasionally need read-only access to the same live run
        // state as the main window, for example to populate comparison-backed
        // setting dropdowns in the layout editor. Returning the shared timer
        // keeps that dependency explicit on MainWindow rather than teaching the
        // generic window trait about run-specific data.
        self.timer.clone()
    }

    pub fn enable_background(&mut self, executor: livesplit_gui::BackgroundExecutor) {
        // Fetch the session catalog independently of module loading. A local
        // override can start immediately even if the network is slow, and an
        // editor opening during startup can share this same pending request.
        let catalog = self.catalog_service.clone();
        self.catalog_warmup = Some(executor.spawn(async move {
            // This only warms the cache; refresh failures are diagnosed by the service.
            let _ = catalog.lookup(String::new()).await;
        }));
        self.background = Some(executor);
        self.apply_the_run_settings();
        self.load_run_auto_splitter_state();
    }

    pub fn apply_the_run_settings(&self) {
        if let Some(executor) = &self.background {
            self.command_sink
                .the_run()
                .configure(self.config.read(Config::the_run_settings), executor);
        }
    }
}

#[cfg(test)]
mod tests {
    //! Saved/live language policy without constructing native hotkey resources.
    //! In-memory config is read only; each live publisher belongs to this fixture.

    use crate::{
        localization::{LiveLanguage, SUPPORTED_LANGUAGES, get_locale_opt, locale},
        windows::main_window::*,
    };

    use std::iter;

    #[test]
    fn saved_selection_observes_automatic_once_and_never_uses_live_preview() {
        use std::{cell::Cell, rc::Rc};
        let observations = Rc::new(Cell::new(0));
        let observed = observations.clone();
        let automatic = localization::AutomaticLanguage::new(move || {
            observed.set(observed.get() + 1);
            Lang::German
        });

        let inputs = MainWindowLanguageInputs {
            live: LiveLanguage::new(Lang::Japanese).reader(),
            automatic: automatic.clone(),
        };

        for &selected in SUPPORTED_LANGUAGES {
            let config: Config =
                serde_yaml::from_str(&format!("general:\n  lang: {}\n", locale(selected)))
                    .expect("the fixture contains a supported saved language");

            assert_eq!(
                locale(MainWindow::configured_language(&config, &inputs.automatic)),
                locale(selected)
            );
        }

        assert_eq!(observations.get(), 0);

        for _ in SUPPORTED_LANGUAGES {
            assert_eq!(
                locale(MainWindow::configured_language(
                    &Config::default(),
                    &inputs.automatic
                )),
                locale(Lang::German)
            );

            assert_eq!(locale(inputs.live.get()), locale(Lang::Japanese));
        }

        assert_eq!(locale(automatic.resolve(None)), locale(Lang::German));
        assert_eq!(observations.get(), 1);
    }

    #[test]
    fn configured_language_stays_saved_across_live_previews_and_automatic_selection() {
        let mut live = LiveLanguage::new(Lang::Japanese);
        let reader = live.reader();

        for selected in iter::once(None).chain(SUPPORTED_LANGUAGES.iter().copied().map(Some)) {
            let config: Config = match selected {
                Some(lang) => {
                    serde_yaml::from_str(&format!("general:\n  lang: {}\n", locale(lang)))
                        .expect("the fixture contains a supported saved language")
                }
                None => Config::default(),
            };

            let saved = selected.unwrap_or(Lang::English);

            for &preview in SUPPORTED_LANGUAGES {
                live.set(preview);
                assert_eq!(locale(reader.get()), locale(preview));

                assert_eq!(
                    locale(MainWindow::configured_language(
                        &config,
                        &localization::AutomaticLanguage::new(|| Lang::English)
                    )),
                    locale(saved)
                );

                assert_eq!(
                    get_locale_opt(config.selected_language()),
                    get_locale_opt(selected)
                );
            }
        }
    }
}
