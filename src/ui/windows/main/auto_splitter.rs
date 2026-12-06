//! Owns the main window's auto-splitter runtime and its load lifecycle.
//!
//! [`Host`] holds the live runtime, the configured-module load, the catalog
//! warm-up and the admission gate shared with editors. Module preparation stays
//! with the catalog service; editor controls, application prompts and the
//! localization of delivered errors stay with the window. Only the UI thread
//! adopts a prepared runtime; unload/activation, persisted settings and
//! background-result publication happen in this order. Editor candidates stay
//! gated until their edited run is accepted.

use crate::{
    integrations::auto_splitter_catalog::{
        self, CatalogError, CatalogService, Installation, PreparationGate,
    },
    localization::{Label, resolve},
    timer::{auto_splitter::prepared::PreparedAutoSplitter, commands::MainWindowCommandSink},
    ui::{
        catalog_errors::catalog_error_text,
        commands::{MainWindowCommand, MessageDialogKind},
        windows::main::MainWindow,
    },
};
use livesplit_core::{Lang, SharedTimer, auto_splitting};
use livesplit_gui::{BackgroundExecutor, BackgroundTask, diagnostics, widgets::Update};
use std::{path::PathBuf, sync::Arc};

type Load = BackgroundTask<Result<Option<Installation>, CatalogError>>;

/// The timer's auto-splitter: the live runtime plus the background work that
/// prepares a module for it.
///
/// Field order is teardown order, and matches the order these had as separate
/// MainWindow fields: the pending tasks are dropped, which closes their result
/// receivers and requests cancellation, before the window's runtime handle is
/// released. A prepared module is only adopted on the UI thread from a result
/// received through `take_load_result`, so a closed receiver means a load
/// that is still running is never adopted.
pub struct Host {
    catalog_service: CatalogService,
    preparation: PreparationGate,
    load: Option<Load>,
    catalog_warmup: Option<BackgroundTask<()>>,
    runtime: Arc<auto_splitting::Runtime<MainWindowCommandSink>>,
    // Cached from the runtime on adoption and unload, so the menu and the
    // background-activity query need neither a runtime call nor a lock.
    path: Option<PathBuf>,
}

impl Host {
    pub fn new(preparation: PreparationGate) -> Self {
        Self {
            catalog_service: CatalogService::default(),
            preparation,
            load: None,
            catalog_warmup: None,
            runtime: Arc::new(auto_splitting::Runtime::new()),
            path: None,
        }
    }

    /// Whether a module is attached to the timer.
    pub fn is_attached(&self) -> bool {
        self.path.is_some()
    }

    pub fn runtime(&self) -> Arc<auto_splitting::Runtime<MainWindowCommandSink>> {
        self.runtime.clone()
    }

    pub fn catalog_service(&self) -> CatalogService {
        self.catalog_service.clone()
    }

    pub fn preparation(&self) -> PreparationGate {
        self.preparation.clone()
    }

    pub fn warm_catalog(&mut self, executor: &BackgroundExecutor) {
        // Fetch the session catalog independently of module loading. A local
        // override can start immediately even if the network is slow, and an
        // editor opening during startup can share this same pending request.
        let catalog = self.catalog_service.clone();
        self.catalog_warmup = Some(executor.spawn(async move {
            // This only warms the cache; refresh failures are diagnosed by the service.
            let _ = catalog.lookup(String::new()).await;
        }));
    }

    /// Replace the attached module with a prepared one. `lang` localizes the
    /// diagnostic for a failed unload of the previous module.
    pub fn adopt(&mut self, prepared: PreparedAutoSplitter, lang: Lang) {
        // Only the UI thread publishes a candidate. Unload the old module
        // before enabling the new sink so two modules cannot drive the timer.
        self.unload(lang);
        self.runtime = prepared.activate();
        self.path = self.runtime.loaded_path();
        self.sync_live_settings_into_timer();
    }

    /// Returns whether there was a live module to publish settings from.
    pub fn sync_live_settings_into_timer(&self) -> bool {
        // Disabled modules retain their stored settings for reactivation.
        if self.runtime.loaded_path().is_none() {
            return false;
        }
        self.runtime.store_settings();
        true
    }

    pub fn suspend_load(&mut self) {
        // The editor takes responsibility for selection while it is open. A
        // startup result must not later replace a choice made in that editor.
        self.load = None;
    }

    pub fn resume_load(
        &mut self,
        executor: Option<&BackgroundExecutor>,
        timer: &SharedTimer,
        sink: &MainWindowCommandSink,
        lang: Lang,
    ) {
        let expected = timer
            .read()
            .unwrap()
            .run()
            .stored_auto_splitter_settings()
            .ok()
            .and_then(|settings| {
                settings
                    .script_path()
                    .filter(|path| !path.is_empty())
                    .map(PathBuf::from)
            });

        // Closing an editor can cancel startup activation or finish a preview
        // for an edited game. The accepted run, not a global registry, determines
        // what to restore. Ordinary closes must not redownload an active module.
        if expected != self.path {
            self.load_configured(executor, timer, sink, lang);
        }
    }

    /// `lang` localizes the diagnostic for a failed unload.
    pub fn unload(&mut self, lang: Lang) {
        // Core clears the loaded module before notifying its worker. A stopped
        // worker warrants a diagnostic but cannot keep the old module active.
        if let Err(error) = self.runtime.unload() {
            diagnostics::report(format_args!(
                "{} {error}",
                resolve(Label::UnloadAutoSplitterFailed, lang)
            ));
        }

        self.path = None;
    }

    /// Unload the attached module and, with an executor, start preparing the
    /// module the timer's run is configured with.
    pub fn load_configured(
        &mut self,
        executor: Option<&BackgroundExecutor>,
        timer: &SharedTimer,
        sink: &MainWindowCommandSink,
        lang: Lang,
    ) {
        self.load = None;
        self.unload(lang);
        let Some(executor) = executor else {
            return;
        };

        let timer = timer.read().unwrap();
        let game = timer.run().game_name().to_owned();
        let settings = timer
            .run()
            .stored_auto_splitter_settings()
            .map_err(|error| error.to_string());
        drop(timer);
        let catalog = self.catalog_service.clone();
        let preparation = self.preparation.clone();
        let sink = sink.clone();
        self.load = Some(executor.spawn(async move {
            let settings = settings.map_err(auto_splitter_catalog::CatalogError::Diagnostic)?;
            auto_splitter_catalog::prepare_configured(game, settings, sink, catalog, preparation)
                .await
        }));
    }

    /// Collect finished background work. Returns the configured-module load's
    /// result once it has finished; the window decides how to present it.
    pub fn take_load_result(&mut self) -> Option<Result<Option<Installation>, CatalogError>> {
        if self
            .catalog_warmup
            .as_mut()
            .and_then(|task| task.take_result())
            .is_some()
        {
            self.catalog_warmup = None;
        }

        let result = self.load.as_mut().and_then(|task| task.take_result())?;
        self.load = None;

        // A task that panicked or was cancelled has no catalog error of its
        // own. Its message is a diagnostic, which presentation shows verbatim.
        Some(result.unwrap_or_else(|error| Err(CatalogError::Diagnostic(error.to_string()))))
    }
}

impl MainWindow {
    pub fn auto_splitter_command_sink(&self) -> MainWindowCommandSink {
        self.command_sink.clone()
    }

    pub fn adopt_auto_splitter(&mut self, prepared: PreparedAutoSplitter) {
        self.auto_splitter
            .adopt(prepared, self.languages.live.get());
    }

    pub fn auto_splitting_runtime(&self) -> Arc<auto_splitting::Runtime<MainWindowCommandSink>> {
        self.auto_splitter.runtime()
    }

    /// Returns whether there was a live module to publish settings from.
    pub fn sync_live_auto_splitter_settings_into_timer(&self) -> bool {
        self.auto_splitter.sync_live_settings_into_timer()
    }

    pub fn catalog_service(&self) -> CatalogService {
        self.auto_splitter.catalog_service()
    }

    /// Editors retain the same admission domain as startup and earlier jobs,
    /// including blocking jobs whose result receiver has already been dropped.
    pub fn auto_splitter_preparation(&self) -> PreparationGate {
        self.auto_splitter.preparation()
    }

    pub fn suspend_auto_splitter_load(&mut self) {
        self.auto_splitter.suspend_load();
    }

    pub fn resume_auto_splitter_load(&mut self) {
        self.auto_splitter.resume_load(
            self.background.as_ref(),
            &self.timer,
            &self.command_sink,
            self.languages.live.get(),
        );
    }

    pub fn unload_auto_splitter(&mut self) {
        self.auto_splitter.unload(self.languages.live.get());
    }

    pub fn load_run_auto_splitter_state(&mut self) {
        self.auto_splitter.load_configured(
            self.background.as_ref(),
            &self.timer,
            &self.command_sink,
            self.languages.live.get(),
        );
    }

    pub fn on_background_work(&mut self) -> Update<MainWindowCommand> {
        let Some(result) = self.auto_splitter.take_load_result() else {
            return Update::none();
        };

        match result {
            Ok(Some(prepared)) => self.adopt_auto_splitter(prepared.module),
            Ok(None) => {
                self.sync_live_auto_splitter_settings_into_timer();
            }
            Err(error) => {
                let lang = self.languages.live.get();
                let (title, description) =
                    load_error_dialog(catalog_error_text(&error, lang), lang);
                // Background results use the same owned command boundary as
                // content events, without waiting for a future menu selection.
                return Update::redraw_with(MainWindowCommand::OpenMessageDialog {
                    title: title.to_owned(),
                    description,
                    kind: MessageDialogKind::Error,
                });
            }
        }

        Update::redraw()
    }
}

/// Compose UI text at delivery so a preference change during loading is respected.
/// Diagnostics remain verbatim after the existing localized prefix and separator.
fn load_error_dialog(error: &str, lang: Lang) -> (&'static str, String) {
    (
        resolve(Label::AutoSplitterFailedTitle, lang),
        format!(
            "{}\n\n{error}",
            resolve(Label::LoadConfiguredAutoSplitterFailed, lang)
        ),
    )
}

#[cfg(test)]
mod tests {
    //! CPU delivery-time presentation with owned errors and injected language.
    //! No MainWindow, hotkeys, runtime work, native UI or global publication.

    use crate::{
        integrations::auto_splitter_catalog::CatalogError,
        localization::{LiveLanguage, SUPPORTED_LANGUAGES},
        ui::windows::main::auto_splitter::*,
    };

    #[test]
    fn load_failure_presentation_uses_delivery_language_and_preserves_diagnostics() {
        let mut language = LiveLanguage::new(Lang::English);
        let reader = language.reader();

        for (error, label) in [
            (
                CatalogError::InvalidDownload,
                Label::InvalidAutoSplitterDownload,
            ),
            (
                CatalogError::NoDataDirectory,
                Label::AutoSplitterDataDirectoryUnavailable,
            ),
            (
                CatalogError::InvalidCatalog,
                Label::InvalidAutoSplitterCatalog,
            ),
            (CatalogError::Unavailable, Label::NoCompatibleAutoSplitters),
        ] {
            // An error may already exist when the user previews another
            // language. Translation and prefix composition happen on delivery.
            let diagnostic = error.to_string();

            for &lang in SUPPORTED_LANGUAGES {
                language.set(lang);
                let (title, description) =
                    load_error_dialog(catalog_error_text(&error, reader.get()), reader.get());
                assert_eq!(title, resolve(Label::AutoSplitterFailedTitle, lang));

                assert_eq!(
                    description,
                    format!(
                        "{}\n\n{}",
                        resolve(Label::LoadConfiguredAutoSplitterFailed, lang),
                        resolve(label, lang)
                    )
                );

                assert_eq!(error.to_string(), diagnostic);
            }
        }

        let external = "  module: <tag> {details}\n診断\r\n";
        let error = CatalogError::Diagnostic(external.to_owned());

        for &lang in SUPPORTED_LANGUAGES {
            language.set(lang);
            let (_, description) =
                load_error_dialog(catalog_error_text(&error, reader.get()), reader.get());

            let prefix = format!(
                "{}\n\n",
                resolve(Label::LoadConfiguredAutoSplitterFailed, lang)
            );

            assert_eq!(description.strip_prefix(&prefix), Some(external));
            assert_eq!(load_error_dialog(external, reader.get()).1, description);
        }
    }
}
