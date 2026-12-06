//! Owns the existing main-window auto-splitter runtime integration and load lifecycle.
//! Module preparation stays with the catalog service; editor controls and application
//! prompts remain outside this module. Only the UI thread adopts a prepared runtime;
//! unload/activation, persisted settings and background-result publication happen in
//! this order. Editor candidates stay gated until their edited run is accepted.

use crate::{
    integrations::auto_splitter_catalog::{self, CatalogService, PreparationGate},
    localization::{Label, resolve},
    timer::{auto_splitter::prepared::PreparedAutoSplitter, commands::MainWindowCommandSink},
    ui::{
        catalog_errors::catalog_error_text,
        commands::{MainWindowCommand, MessageDialogKind},
        windows::main::MainWindow,
    },
};
use livesplit_core::{Lang, auto_splitting};
use livesplit_gui::{diagnostics, widgets::Update};
use std::{path::PathBuf, sync::Arc};

impl MainWindow {
    pub fn auto_splitter_command_sink(&self) -> MainWindowCommandSink {
        self.command_sink.clone()
    }

    pub fn adopt_auto_splitter(&mut self, prepared: PreparedAutoSplitter) {
        // Only the UI thread publishes a candidate. Unload the old module
        // before enabling the new sink so two modules cannot drive the timer.
        self.unload_auto_splitter();
        self.auto_splitting_runtime = prepared.activate();
        self.auto_splitter_path = self.auto_splitting_runtime.loaded_path();
        self.sync_live_auto_splitter_settings_into_timer();
    }

    pub fn auto_splitting_runtime(&self) -> Arc<auto_splitting::Runtime<MainWindowCommandSink>> {
        self.auto_splitting_runtime.clone()
    }

    /// Returns whether there was a live module to publish settings from.
    pub fn sync_live_auto_splitter_settings_into_timer(&self) -> bool {
        // Disabled modules retain their stored settings for reactivation.
        if self.auto_splitting_runtime.loaded_path().is_none() {
            return false;
        }
        self.auto_splitting_runtime.store_settings();
        true
    }

    pub fn catalog_service(&self) -> CatalogService {
        self.catalog_service.clone()
    }

    /// Editors retain the same admission domain as startup and earlier jobs,
    /// including blocking jobs whose result receiver has already been dropped.
    pub fn auto_splitter_preparation(&self) -> PreparationGate {
        self.auto_splitter_preparation.clone()
    }

    pub fn suspend_auto_splitter_load(&mut self) {
        // The editor takes responsibility for selection while it is open. A
        // startup result must not later replace a choice made in that editor.
        self.auto_splitter_load = None;
    }

    pub fn resume_auto_splitter_load(&mut self) {
        let expected = self
            .timer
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
        if expected != self.auto_splitter_path {
            self.load_run_auto_splitter_state();
        }
    }

    pub fn unload_auto_splitter(&mut self) {
        // Core clears the loaded module before notifying its worker. A stopped
        // worker warrants a diagnostic but cannot keep the old module active.
        if let Err(error) = self.auto_splitting_runtime.unload() {
            diagnostics::report(format_args!(
                "{} {error}",
                self.resolve(Label::UnloadAutoSplitterFailed)
            ));
        }

        self.auto_splitter_path = None;
    }

    pub fn load_run_auto_splitter_state(&mut self) {
        self.auto_splitter_load = None;
        self.unload_auto_splitter();
        let Some(executor) = &self.background else {
            return;
        };

        let timer = self.timer.read().unwrap();
        let game = timer.run().game_name().to_owned();
        let settings = timer
            .run()
            .stored_auto_splitter_settings()
            .map_err(|error| error.to_string());
        drop(timer);
        let catalog = self.catalog_service.clone();
        let preparation = self.auto_splitter_preparation.clone();
        let sink = self.command_sink.clone();
        self.auto_splitter_load = Some(executor.spawn(async move {
            let settings = settings.map_err(auto_splitter_catalog::CatalogError::Diagnostic)?;
            auto_splitter_catalog::prepare_configured(game, settings, sink, catalog, preparation)
                .await
        }));
    }

    pub fn on_background_work(&mut self) -> Update<MainWindowCommand> {
        if self
            .catalog_warmup
            .as_mut()
            .and_then(|task| task.take_result())
            .is_some()
        {
            self.catalog_warmup = None;
        }

        let Some(result) = self
            .auto_splitter_load
            .as_mut()
            .and_then(|task| task.take_result())
        else {
            return Update::none();
        };

        self.auto_splitter_load = None;

        match result
            .map_err(|error| error.to_string())
            .and_then(|result| {
                result.map_err(|error| {
                    catalog_error_text(&error, self.languages.live.get()).to_owned()
                })
            }) {
            Ok(Some(prepared)) => self.adopt_auto_splitter(prepared.module),
            Ok(None) => {
                self.sync_live_auto_splitter_settings_into_timer();
            }
            Err(error) => {
                let (title, description) = load_error_dialog(&error, self.languages.live.get());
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
