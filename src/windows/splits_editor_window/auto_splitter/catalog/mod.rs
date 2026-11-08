//! Auto-splitter discovery/selection state and asynchronous result adoption.
//!
//! The application supplies the shared preparation gate; callers cancel receivers
//! when selections change while running blocking work retains its admission.
//! File replacement and compilation belong to the catalog service, and all widget
//! state and live runtime adoption remain confined to the UI thread.
//! Content refresh uses the caller's resolved language without changing task state
//! or replacing unchanged action/local-input widgets.
//! Text/source controls capture the owner's appearance on refresh; cached local
//! and action buttons keep their separate replacement boundaries and focus state.

use crate::{
    auto_splitter_catalog::{
        self, CatalogEntry, CatalogError, CatalogService, PreparationGate, PreparedAutoSplitter,
    },
    browser,
    localization::{Label, resolve},
    timer_command_sink::MainWindowCommandSink,
    windows::{
        catalog_error_text::catalog_error_text,
        splits_editor_window::{
            action::{SplitsEditorAction, SplitsEditorCommand},
            auto_splitter::{AutoSplitterCommand, AutoSplitterEdit},
            layout::{FixedSize, SPLITS_EDITOR_SIDE_BUTTON_WIDTH, side_button},
            util::sync_text_input,
        },
    },
};
use livesplit_core::{Lang, StoredAutoSplitterSettings, auto_splitting};
use livesplit_gui::{
    BackgroundExecutor, BackgroundTask,
    widgets::{
        Button, ButtonEnabledHandle, Column, Flexible, Row, Slot, SlotHandle, Spacer, TextBlock,
        TextBlockStyle, TextInput, Toggle, ToggleHandle, VerticalAlign,
    },
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::task;

type LookupTask = BackgroundTask<Result<Option<CatalogEntry>, CatalogError>>;
type InstallTask = BackgroundTask<Result<PreparedAutoSplitter, CatalogError>>;

#[derive(PartialEq, Eq)]
pub struct CatalogActions {
    primary: Option<SplitsEditorCommand>,
    enabled: bool,
    website: bool,
}

/// Discovery follows the existing game field. Lookup and installation have
/// separate receivers: changing games cancels both, while an unrelated refresh
/// of widget chrome cannot restart downloads or discard typed local paths.
pub struct AutoSplitterSelection {
    executor: Option<BackgroundExecutor>,
    sink: Option<MainWindowCommandSink>,
    service: CatalogService,
    preparation: PreparationGate,
    lookup: Option<LookupTask>,
    install: Option<InstallTask>,
    website: Option<BackgroundTask<Result<(), String>>>,
    game: String,
    entry: Option<CatalogEntry>,
    lookup_done: bool,
    active: bool,
    local_override: ToggleHandle,
    was_local: bool,
    status: Option<Label>,
    error: Option<CatalogError>,
    panel: SlotHandle<SplitsEditorAction>,
    pub actions: SlotHandle<SplitsEditorAction>,
    pub actions_state: Option<CatalogActions>,
    local_controls: SlotHandle<SplitsEditorAction>,
    pub local_controls_initialized: bool,
    pub inactive_settings: Option<StoredAutoSplitterSettings>,
    pub confirm_enabled: ButtonEnabledHandle,
}
impl AutoSplitterSelection {
    pub fn new(preparation: PreparationGate) -> Self {
        Self {
            executor: None,
            sink: None,
            service: CatalogService::default(),
            preparation,
            lookup: None,
            install: None,
            website: None,
            game: String::new(),
            entry: None,
            lookup_done: false,
            active: false,
            local_override: ToggleHandle::new(false),
            was_local: false,
            status: None,
            error: None,
            panel: SlotHandle::new(Column::new()),
            actions: SlotHandle::new(Column::new()),
            actions_state: None,
            local_controls: SlotHandle::new(Column::new()),
            local_controls_initialized: false,
            inactive_settings: None,
            confirm_enabled: ButtonEnabledHandle::new(true),
        }
    }

    pub fn build(&self) -> Slot<SplitsEditorAction> {
        Slot::new(self.panel.clone())
    }

    pub fn cancel(&mut self) {
        self.install = None;
        self.status = None;
        self.error = None;
        self.confirm_enabled.set(true);
    }
}
impl AutoSplitterEdit<'_> {
    pub fn enable_background(
        &mut self,
        executor: BackgroundExecutor,
        sink: MainWindowCommandSink,
        service: CatalogService,
        game: String,
    ) {
        self.state.catalog.executor = Some(executor);
        self.state.catalog.sink = Some(sink);
        self.state.catalog.service = service;
        let stored = self.editor.run().stored_auto_splitter_settings().ok();
        let path = self
            .state
            .auto_splitter_settings
            .active_runtime_path
            .clone()
            .or_else(|| {
                stored
                    .as_ref()
                    .and_then(|settings| settings.script_path().map(PathBuf::from))
            });
        self.state.catalog.inactive_settings = stored;
        self.configure_game_auto_splitter(path, game);
    }

    fn configure_game_auto_splitter(&mut self, stored_path: Option<PathBuf>, game: String) {
        self.state.catalog.game = game;
        self.state.catalog.lookup = None;
        self.state.catalog.website = None;
        self.state.catalog.cancel();
        self.state.catalog.entry = None;
        self.state.catalog.lookup_done = false;
        self.state.catalog.active = self
            .state
            .auto_splitter_settings
            .active_runtime_path
            .is_some();
        let local = stored_path
            .as_deref()
            .is_some_and(|path| !auto_splitter_catalog::is_in_managed_directory(path));
        self.state.catalog.local_override.set(local);
        self.state.catalog.was_local = local;
        self.load_auto_splitter_catalog();

        if let Some(path) = stored_path
            && !self.state.catalog.active
        {
            let mut settings = self
                .state
                .catalog
                .inactive_settings
                .clone()
                .unwrap_or_default();
            settings.set_script_path(Some(path.to_string_lossy().into_owned()));
            let game = self.state.catalog.game.clone();
            let service = self.state.catalog.service.clone();
            let preparation = self.state.catalog.preparation.clone();

            if let (Some(executor), Some(sink)) =
                (&self.state.catalog.executor, &self.state.catalog.sink)
            {
                let sink = sink.clone();
                // Use the same restoration path as startup, including loading
                // an installed module if discovery fails while offline.
                self.state.catalog.install = Some(executor.spawn(async move {
                    auto_splitter_catalog::prepare_configured(
                        game,
                        settings,
                        sink,
                        service,
                        preparation,
                    )
                    .await?
                    .ok_or(CatalogError::Unavailable)
                }));
                self.state.catalog.status = Some(Label::InstallingAutoSplitter);
                self.state.catalog.confirm_enabled.set(false);
            }
        }

        self.refresh_catalog(self.state.language.get());
    }

    pub fn load_auto_splitter_catalog(&mut self) {
        let Some(executor) = &self.state.catalog.executor else {
            return;
        };

        let service = self.state.catalog.service.clone();
        let game = self.state.catalog.game.clone();
        self.state.catalog.lookup = Some(executor.spawn(async move { service.lookup(game).await }));
        self.state.catalog.error = None;

        if self.state.catalog.install.is_none() {
            self.state.catalog.status = None;
        }

        self.refresh_catalog(self.state.language.get());
    }

    /// Return true when the controller must clear the previously active module.
    /// This runs on metadata changes regardless of which tab is currently open.
    pub fn sync_catalog_controls(&mut self, game: String) -> bool {
        if game != self.state.catalog.game && self.state.catalog.executor.is_some() {
            self.state.catalog.inactive_settings = None;
            self.state.auto_splitter_settings.active_runtime_path = None;
            self.state.auto_splitter_settings.selected_path = None;
            self.state.auto_splitter_settings.clear();
            // Clearing the model before unloading leaves no structural diff
            // for the next runtime poll. Remove the previous game's widgets now.
            self.refresh_auto_splitter_settings_panel();
            sync_text_input(&self.state.auto_splitter_path, "");
            self.state.auto_splitter_path_edit_deadline = None;
            self.configure_game_auto_splitter(None, game);
            return true;
        }

        let local = self.state.catalog.local_override.get();

        if local != self.state.catalog.was_local {
            self.retain_inactive_settings();
            self.state.catalog.cancel();
            self.state.catalog.was_local = local;
            self.state.catalog.active = false;
            self.refresh_catalog(self.state.language.get());
            return true;
        }

        false
    }

    /// Retain settings for reactivation and updates, but never transfer one
    /// explicitly selected local module's settings to a different module.
    fn settings_for_activation(&self, local_path: Option<&Path>) -> StoredAutoSplitterSettings {
        let stored = if self
            .state
            .auto_splitter_settings
            .active_runtime_path
            .is_some()
            && self.state.auto_splitter_settings.selected_path
                == self.state.auto_splitter_settings.active_runtime_path
        {
            self.stored_auto_splitter_settings_snapshot()
        } else {
            self.state
                .catalog
                .inactive_settings
                .clone()
                .unwrap_or_else(|| self.stored_auto_splitter_settings_snapshot())
        };

        let belongs = stored.script_path().is_none_or(|old| match local_path {
            Some(path) => Path::new(old) == path,
            None => self.state.catalog.entry.as_ref().is_some_and(|entry| {
                auto_splitter_catalog::is_managed_installation(Path::new(old), entry)
            }),
        });

        if belongs {
            stored
        } else {
            StoredAutoSplitterSettings::new()
        }
    }

    pub fn download_auto_splitter(&mut self) {
        if self.state.catalog.install.is_some() {
            return;
        }

        let Some(entry) = self.state.catalog.entry.clone() else {
            return;
        };

        let (Some(executor), Some(sink)) = (&self.state.catalog.executor, &self.state.catalog.sink)
        else {
            return;
        };

        let sink = sink.clone();
        let settings = self.settings_for_activation(None);
        let preparation = self.state.catalog.preparation.clone();
        self.state.auto_splitter_path_edit_deadline = None;
        self.state.catalog.install = Some(executor.spawn(async move {
            auto_splitter_catalog::download_and_prepare(entry, sink, settings, preparation).await
        }));
        self.state.catalog.status = Some(Label::InstallingAutoSplitter);
        self.state.catalog.error = None;
        self.state.catalog.confirm_enabled.set(false);
        self.refresh_catalog(self.state.language.get());
    }

    pub fn prepare_auto_splitter_path(&mut self, path: PathBuf) {
        let (Some(executor), Some(sink)) = (&self.state.catalog.executor, &self.state.catalog.sink)
        else {
            return;
        };

        let sink = sink.clone();
        self.state.catalog.local_override.set(true);
        self.state.catalog.was_local = true;
        let settings = self.settings_for_activation(Some(&path));
        let preparation = self.state.catalog.preparation.clone();
        self.state.catalog.install = Some(executor.spawn(async move {
            auto_splitter_catalog::prepare_local(path, sink, settings, preparation).await
        }));
        self.state.catalog.status = Some(Label::InstallingAutoSplitter);
        self.state.catalog.error = None;
        self.state.catalog.confirm_enabled.set(false);
        self.refresh_catalog(self.state.language.get());
    }

    fn retain_inactive_settings(&mut self) {
        // Clearing the path input may already have captured the previous module
        // before clearing its widgets. Keep that identity in memory so choosing
        // a different local module cannot inherit the old module's settings.
        if self.selected_auto_splitter_path().is_some()
            || self.state.catalog.inactive_settings.is_none()
        {
            self.state.catalog.inactive_settings =
                Some(self.stored_auto_splitter_settings_snapshot());
        }
    }

    pub fn deactivate_auto_splitter(&mut self) {
        self.retain_inactive_settings();
        self.state.catalog.cancel();
        self.state.catalog.active = false;
        self.refresh_catalog(self.state.language.get());
    }

    pub fn cancel_auto_splitter_download(&mut self) {
        self.state.catalog.cancel();

        self.apply_live_auto_splitter_selection(
            self.state
                .auto_splitter_settings
                .active_runtime_path
                .clone(),
        );

        self.refresh_catalog(self.state.language.get());
    }

    pub fn open_auto_splitter_website(&mut self) {
        let Some(url) = self
            .state
            .catalog
            .entry
            .as_ref()
            .and_then(|entry| entry.website.clone())
        else {
            return;
        };

        let Some(executor) = &self.state.catalog.executor else {
            return;
        };
        // Starting the default browser can wait on the shell or DDE. Keep that
        // operation off the UI thread too, even though it needs no HTTP here.
        self.state.catalog.website = Some(executor.spawn(async move {
            task::spawn_blocking(move || browser::open(&url))
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())
        }));
    }

    pub fn take_background_result(&mut self) -> (bool, Option<PreparedAutoSplitter>) {
        let mut changed = false;

        if let Some(result) = self
            .state
            .catalog
            .website
            .as_mut()
            .and_then(BackgroundTask::take_result)
        {
            self.state.catalog.website = None;

            if let Err(error) = result
                .map_err(|error| error.to_string())
                .and_then(|result| result)
            {
                self.state.catalog.status = Some(Label::AutoSplitterWebsiteFailed);
                self.state.catalog.error = Some(CatalogError::Diagnostic(error));
                changed = true;
            }
        }

        if let Some(result) = self
            .state
            .catalog
            .lookup
            .as_mut()
            .and_then(BackgroundTask::take_result)
        {
            changed = true;
            self.state.catalog.lookup = None;
            self.state.catalog.lookup_done = true;

            match result
                .map_err(|error| CatalogError::Diagnostic(error.to_string()))
                .and_then(|result| result)
            {
                Ok(entry) => {
                    self.state.catalog.entry = entry;

                    // Refine the cheap directory check once discovery finishes.
                    // An active module with a different canonical path is local,
                    // even if the user picked a file from our cache directory.
                    if let Some(path) = &self.state.auto_splitter_settings.active_runtime_path {
                        let local = !self.state.catalog.entry.as_ref().is_some_and(|entry| {
                            auto_splitter_catalog::is_managed_installation(path, entry)
                        });
                        self.state.catalog.local_override.set(local);
                        self.state.catalog.was_local = local;
                    }
                }
                Err(error) => {
                    self.state.catalog.status = Some(Label::AutoSplitterCatalogFailed);
                    self.state.catalog.error = Some(error);
                }
            }
        }

        let mut prepared = None;

        if let Some(result) = self
            .state
            .catalog
            .install
            .as_mut()
            .and_then(BackgroundTask::take_result)
        {
            changed = true;
            self.state.catalog.install = None;
            self.state.catalog.status = None;
            self.state.catalog.confirm_enabled.set(true);

            match result
                .map_err(|error| CatalogError::Diagnostic(error.to_string()))
                .and_then(|result| result)
            {
                Ok(mut module) => {
                    if let Some(warning) = module.warning.take() {
                        self.state.catalog.status = Some(Label::AutoSplitterUsingCached);
                        self.state.catalog.error = Some(warning);
                    }

                    prepared = Some(module);
                }
                Err(error) => {
                    self.state.catalog.status = Some(Label::LoadSelectedAutoSplitterFailed);
                    self.state.catalog.error = Some(error);

                    self.apply_live_auto_splitter_selection(
                        self.state
                            .auto_splitter_settings
                            .active_runtime_path
                            .clone(),
                    );
                }
            }
        }

        if changed {
            self.refresh_catalog(self.state.language.get());
        }

        (changed, prepared)
    }

    pub fn adopt_auto_splitter(
        &mut self,
        runtime: Arc<auto_splitting::Runtime<MainWindowCommandSink>>,
    ) {
        self.state.catalog.inactive_settings = None;

        if self.state.catalog.lookup_done
            && self.state.catalog.error.is_none()
            && let Some(path) = runtime.loaded_path()
        {
            let local =
                !self.state.catalog.entry.as_ref().is_some_and(|entry| {
                    auto_splitter_catalog::is_managed_installation(&path, entry)
                });
            self.state.catalog.local_override.set(local);
            self.state.catalog.was_local = local;
        }

        self.state.active_auto_splitting_runtime = runtime;
        self.state.auto_splitter_settings.clear();
        self.apply_live_auto_splitter_selection(
            self.state.active_auto_splitting_runtime.loaded_path(),
        );
        self.refresh_auto_splitter_settings_panel();
    }

    pub fn refresh_catalog(&mut self, lang: Lang) {
        self.state.catalog.active = self
            .state
            .auto_splitter_settings
            .active_runtime_path
            .is_some();
        let content_appearance = self.state.appearance.get();

        let style = TextBlockStyle {
            wrap: true,
            ..content_appearance.muted_text_style()
        };

        // Keep the source selector anchored above source-specific content, so
        // toggling local mode or completing a lookup never moves the control.
        let mut content = Column::new().spacing(12.0).push(Toggle::new_with_style(
            resolve(Label::UseLocalAutoSplitter, lang),
            self.state.catalog.local_override.clone(),
            content_appearance.toggle_style(),
        ));
        let local = self.state.catalog.local_override.get();

        // Discovery describes the managed module for the game, not an arbitrary
        // local file. Keep it available when switching back, but do not present
        // its metadata or lookup status as information about the local module.
        if !local {
            if self.state.catalog.lookup.is_some() && self.state.catalog.entry.is_none() {
                content = content.push(TextBlock::new(
                    resolve(Label::LoadingAutoSplitterCatalog, lang),
                    style.clone(),
                ));
            } else if let Some(entry) = &self.state.catalog.entry {
                content = content.push(TextBlock::new(&entry.description, style.clone()));
            } else if self.state.catalog.lookup_done && self.state.catalog.error.is_none() {
                content = content.push(TextBlock::new(
                    resolve(Label::NoCompatibleAutoSplitters, lang),
                    style.clone(),
                ));
            }
        }

        let installing = self.state.catalog.install.is_some();

        let actions = CatalogActions {
            // Cancellation occupies the activation slot while loading instead
            // of briefly adding another row and moving the sidebar controls.
            primary: if installing {
                Some(SplitsEditorCommand::AutoSplitter(
                    AutoSplitterCommand::CancelAutoSplitterDownload,
                ))
            } else if self.state.catalog.active {
                Some(SplitsEditorCommand::AutoSplitter(
                    AutoSplitterCommand::DeactivateAutoSplitter,
                ))
            } else if !local {
                Some(SplitsEditorCommand::AutoSplitter(
                    AutoSplitterCommand::DownloadAutoSplitter,
                ))
            } else {
                None
            },
            enabled: installing || self.state.catalog.active || self.state.catalog.entry.is_some(),
            website: !local
                && self
                    .state
                    .catalog
                    .entry
                    .as_ref()
                    .is_some_and(|entry| entry.website.is_some()),
        };

        // Async discovery can change the available actions while another tab is
        // selected. A shared slot keeps the sidebar current without rebuilding
        // the editor shell. Reuse unchanged actions to preserve keyboard focus
        // and avoid allocations; replacement buttons get hover from the GUI.
        if self.state.catalog.actions_state.as_ref() != Some(&actions) {
            // Status-only refreshes retain the actual buttons/focus. Capture the
            // owner's palette only when this action set already needs replacement.
            let appearance = self.state.appearance.get();
            let mut buttons = Column::new().spacing(8.0);

            if let Some(action) = &actions.primary {
                buttons = buttons.push(
                    side_button(action.clone(), &self.state.language, appearance)
                        .with_enabled(actions.enabled),
                );
            }

            if actions.website {
                buttons = buttons.push(side_button(
                    SplitsEditorCommand::AutoSplitter(AutoSplitterCommand::AutoSplitterWebsite),
                    &self.state.language,
                    appearance,
                ));
            }

            // Even a local, inactive splitter has the same sidebar width as
            // the other tabs; an empty action list must not shift the content.
            if actions.primary.is_none() && !actions.website {
                buttons = buttons.push(FixedSize::new(
                    Spacer::new(0.0),
                    SPLITS_EDITOR_SIDE_BUTTON_WIDTH,
                    0.0,
                ));
            }

            self.state.catalog.actions.set_child(buttons);
            self.state.catalog.actions_state = Some(actions);
        }

        if !local
            || !matches!(
                self.state.catalog.status,
                Some(Label::AutoSplitterCatalogFailed)
            )
        {
            if let Some(status) = self.state.catalog.status {
                content = content.push(TextBlock::new(resolve(status, lang), style.clone()));
            }

            if let Some(error) = &self.state.catalog.error {
                content = content.push(TextBlock::new(
                    catalog_error_text(error, lang),
                    style.clone(),
                ));

                if !local
                    && self.state.catalog.lookup.is_none()
                    && self.state.catalog.entry.is_none()
                {
                    content = content.push(Button::with_style(
                        SplitsEditorCommand::AutoSplitter(
                            AutoSplitterCommand::LoadAutoSplitterCatalog,
                        )
                        .with_language(&self.state.language),
                        content_appearance.dialog_button_style(),
                    ));
                }
            }
        }

        if local {
            content = content.push(TextBlock::new(
                resolve(Label::LocalAutoSplitterDescription, lang),
                style,
            ));

            if !self.state.catalog.local_controls_initialized {
                self.state.catalog.local_controls.set_child(
                    Row::new()
                        .spacing(12.0)
                        .vertical_align(VerticalAlign::Center)
                        .push(
                            Flexible::new(TextInput::retained(
                                self.state.auto_splitter_path.clone(),
                                &self.state.popups,
                            ))
                            .grow(1.0)
                            .shrink(1.0),
                        )
                        // Let the path field absorb a narrow layout. The button
                        // needs its measured width for translated labels.
                        .push(
                            Flexible::new(Button::with_style(
                                SplitsEditorCommand::AutoSplitter(
                                    AutoSplitterCommand::ChooseAutoSplitter,
                                )
                                .with_language(&self.state.language),
                                content_appearance.dialog_button_style(),
                            ))
                            .shrink(0.0),
                        ),
                );

                self.state.catalog.local_controls_initialized = true;
            }

            // Retain the input widget itself across async status updates, not
            // only its text handle, so downloads cannot steal keyboard focus.
            content = content.push(Slot::new(self.state.catalog.local_controls.clone()));
        }

        self.state.catalog.panel.set_child(content);
    }
}

#[cfg(test)]
mod tests {
    //! CPU editor discovery/error content with private runtimes and dependencies.
    //! Native windows and downloads are outside these fixtures; language is read
    //! at the existing UI boundary without changing global preferences.

    mod appearance;
    mod presentation;

    fn window() -> SplitsEditorWindow {
        window_with_appearance(LiveAppearance::new(Appearance::Dark).reader())
    }

    fn window_with_appearance(appearance: AppearanceHandle) -> SplitsEditorWindow {
        let mut run = Run::new();
        run.push_segment(Segment::new("Test"));
        let timer = Timer::new(run.clone()).unwrap().into_shared();
        SplitsEditorWindow::new(
            run,
            None,
            Arc::new(auto_splitting::Runtime::new()),
            timer,
            SharedConfig::default(),
            PreparationGate::new(),
            SplitsEditorWindowUiInputs {
                clipboard: Default::default(),
                popups: PopupCommandQueue::new().producer(),
                language: LiveLanguage::new(Lang::English).reader(),
                appearance,
            },
        )
    }

    use crate::{
        auto_splitter_catalog::{CatalogEntry, CatalogError, PreparationGate},
        config::SharedConfig,
        localization::{Label, LiveLanguage},
        windows::{
            WindowContent, WindowWidget,
            splits_editor_window::{
                SplitsEditorWindow, SplitsEditorWindowUiInputs, action::SplitsEditorTab,
                util::sync_text_input,
            },
        },
    };

    use livesplit_core::{
        Lang, Run, Segment, StoredAutoSplitterSettings, Timer,
        auto_splitting::{
            self,
            settings::{Map as AutoSplitterSettingsMap, Value as AutoSplitterSettingValue},
        },
    };

    use livesplit_gui::{
        FontContext, NativeSwitch, PopupCommandQueue,
        skia_safe::{EncodedImageFormat, FontMgr, surfaces},
        theme::{Appearance, AppearanceHandle, LiveAppearance},
        widgets::{Event, Widget},
    };

    use std::{
        env, fs,
        path::{Path, PathBuf},
        sync::Arc,
    };

    #[test]
    fn a_native_switch_click_reaches_the_catalog_as_input() {
        // The source toggle has no message: the window applies its handle when
        // it synchronizes controls after input. A native switch click changes
        // the handle when the runner delivers it as `NativeSwitchActivated`, so
        // that event must synchronize like a pointer click.
        let mut window = window();
        assert!(!window.auto_splitter.catalog.was_local);

        window.auto_splitter.catalog.local_override.set(true);
        let _ = WindowWidget::handle_event(
            &mut window,
            Event::NativeSwitchActivated(NativeSwitch::unowned()),
        );

        assert!(window.auto_splitter.catalog.was_local);
    }

    #[test]
    fn catalog_failure_and_warning_content_stays_localized_without_diagnostic_codes() {
        use crate::localization::resolve;

        let lang = Lang::English;
        let fonts = FontContext::new(FontMgr::new());

        for (error, expected) in [
            (
                CatalogError::InvalidDownload,
                resolve(Label::InvalidAutoSplitterDownload, lang),
            ),
            (
                CatalogError::NoDataDirectory,
                resolve(Label::AutoSplitterDataDirectoryUnavailable, lang),
            ),
            (
                CatalogError::InvalidCatalog,
                resolve(Label::InvalidAutoSplitterCatalog, lang),
            ),
            (
                CatalogError::Unavailable,
                resolve(Label::NoCompatibleAutoSplitters, lang),
            ),
            (
                CatalogError::Diagnostic("module: {details} 診断".to_owned()),
                "module: {details} 診断",
            ),
        ] {
            let builtin = !matches!(error, CatalogError::Diagnostic(_));
            let diagnostic = error.to_string();
            let mut window = window();
            window.shell.active_tab = SplitsEditorTab::AutoSplitter;
            window
                .shell
                .timing_tabs
                .set_selected(SplitsEditorTab::AutoSplitter.index(window.speedrun_com.enabled()));
            window.auto_splitter.catalog.lookup_done = true;
            window.auto_splitter.catalog.status = Some(Label::AutoSplitterUsingCached);
            window.auto_splitter.catalog.error = Some(error);
            {
                let lang = window.language.get();
                window.auto_splitter_edit().refresh_catalog(lang)
            };

            window.rebuild_root();
            let (tree, _) = window
                .accessibility_tree("editor", &fonts, 1000.0, 700.0)
                .expect("the in-memory editor lays out using embedded fonts")
                .into_parts();

            assert!(
                tree.nodes
                    .iter()
                    .any(|(_, node)| node.label() == Some(expected))
            );

            assert!(tree.nodes.iter().any(|(_, node)| {
                node.label() == Some(resolve(Label::AutoSplitterUsingCached, lang))
            }));

            if builtin {
                assert!(
                    !tree
                        .nodes
                        .iter()
                        .any(|(_, node)| node.label() == Some(diagnostic.as_str()))
                );
            }
        }
    }

    #[test]
    fn discovery_tab_shows_the_game_match_and_hides_local_controls_until_requested() {
        let mut window = window();
        window.shell.active_tab = SplitsEditorTab::AutoSplitter;
        window
            .shell
            .timing_tabs
            .set_selected(SplitsEditorTab::AutoSplitter.index(window.speedrun_com.enabled()));
        window.auto_splitter.catalog.lookup_done = true;
        window.auto_splitter.catalog.entry = Some(CatalogEntry {
            canonical_game: "Example Game".into(),
            description: "Automatically starts, splits, and resets for Example Game.".into(),
            website: Some("https://example.com".into()),
            url: "https://example.com/module.wasm".into(),
        });

        sync_text_input(
            &window.auto_splitter.auto_splitter_path,
            "local-override.wasm",
        );

        {
            let lang = window.language.get();
            window.auto_splitter_edit().refresh_catalog(lang)
        };

        window.rebuild_root();
        let fonts = FontContext::new(FontMgr::new());

        let labels = |window: &mut SplitsEditorWindow| {
            let (tree, _) = window
                .accessibility_tree("editor", &fonts, 1000.0, 700.0)
                .unwrap()
                .into_parts();
            tree.nodes
                .into_iter()
                .filter_map(|(_, node)| node.label().map(str::to_owned))
                .collect::<Vec<_>>()
        };

        let automatic = labels(&mut window);

        for label in [
            Label::ActivateAutoSplitter,
            Label::AutoSplitterWebsite,
            Label::UseLocalAutoSplitter,
        ] {
            assert!(automatic.iter().any(|text| text == window.resolve(label)));
        }

        assert!(
            !automatic
                .iter()
                .any(|text| text == window.resolve(Label::LocalAutoSplitterDescription))
        );

        let render = |window: &mut SplitsEditorWindow, suffix: &str| {
            if let Some(path) = env::var_os("LSO_TEST_CATALOG_RENDER_PATH") {
                let mut surface = surfaces::raster_n32_premul((1000, 700)).unwrap();
                window
                    .shell
                    .root
                    .draw(surface.canvas(), &fonts, false)
                    .unwrap();
                let png = surface
                    .image_snapshot()
                    .encode(None, EncodedImageFormat::PNG, None)
                    .unwrap();
                fs::write(PathBuf::from(path).with_extension(suffix), png.as_bytes()).unwrap();
            }
        };

        render(&mut window, "png");
        window.auto_splitter.catalog.local_override.set(true);
        {
            let lang = window.language.get();
            window.auto_splitter_edit().refresh_catalog(lang)
        };

        let local = labels(&mut window);

        assert!(
            local
                .iter()
                .any(|text| text == window.resolve(Label::LocalAutoSplitterDescription))
        );

        assert_eq!(
            window.auto_splitter.auto_splitter_path.text(),
            "local-override.wasm"
        );

        render(&mut window, "local.png");
    }

    #[test]
    fn disabling_clears_the_run_path_but_keeps_settings_for_reactivation() {
        let mut window = window();
        let mut stored = StoredAutoSplitterSettings::new();
        stored.set_script_path(Some("installed.wasm"));
        let mut map = AutoSplitterSettingsMap::new();
        map.insert("custom".into(), AutoSplitterSettingValue::Bool(false));
        stored.set_settings_map(map);
        window.auto_splitter.catalog.inactive_settings = Some(stored.clone());
        window.apply_live_auto_splitter_selection(None);
        let disabled = window
            .auto_splitter_edit()
            .stored_auto_splitter_settings_snapshot();
        assert!(disabled.script_path().is_none());
        assert_eq!(disabled.settings_map(), stored.settings_map());
        // Serialize through the actual splits payload. Reopening without any
        // application configuration must still know that this module is off.
        let restored = StoredAutoSplitterSettings::parse(&disabled.to_xml_string()).unwrap();
        assert!(restored.script_path().is_none());
        assert_eq!(restored.settings_map(), stored.settings_map());

        assert_eq!(
            window
                .auto_splitter
                .timer
                .read()
                .unwrap()
                .run()
                .stored_auto_splitter_settings()
                .unwrap(),
            disabled
        );

        assert_eq!(
            window
                .auto_splitter_edit()
                .settings_for_activation(Some(Path::new("installed.wasm")))
                .settings_map(),
            stored.settings_map()
        );

        assert!(
            window
                .auto_splitter_edit()
                .settings_for_activation(Some(Path::new("different.wasm")))
                .is_empty()
        );
    }
}
