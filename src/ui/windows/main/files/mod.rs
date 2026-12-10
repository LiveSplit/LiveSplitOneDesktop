//! Owns existing splits/layout new, open and save operations and the file
//! choosers they need. Showing a chooser, and continuing once it answered,
//! belong to the application, as do prompt sequencing and workflows; geometry
//! and module activation live in sibling implementations. Calls run on the UI
//! thread; preserve lock scopes, live-settings capture, saved flags and resize
//! publication order.

mod action;

pub use action::finish_file_action;

use crate::{
    localization::Label,
    storage::{
        config::Config,
        documents::{
            self as document, AutoSplitterData, EmptyRun, Kind, Prepared, SaveDestination,
            SplitsSnapshot,
        },
    },
    timer::commands::{ResetSaveDocument, ResetSaves},
    ui::{
        document_errors,
        windows::main::{
            MainWindow,
            files::action::{FileAction, FileActionError, FileActionResult, SaveEffect},
        },
    },
    workflows::save_before_action::SplitsSave,
};
use livesplit_core::Layout;
use livesplit_gui::file_chooser::FileChooser;
use std::rc::Rc;

/// A main window file operation that continues with a path the user chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainWindowFile {
    Open(Kind),
    /// Save the splits to the chosen path, which they are then saved to.
    SaveSplits(SplitsSave),
    /// Save the layout to the chosen path, which it is then saved to.
    SaveLayout,
}

/// Only choosing a destination changes the run's linked layout. Overwriting
/// the current layout must preserve the run's existing link.
enum LayoutSave {
    Current,
    SaveAs,
}

/// How far a file operation got without asking the user for a path.
pub enum FileStep {
    Finished(FileActionResult),
    /// The application resumes the operation once the user
    /// chose a path in this chooser.
    Choose(FileChooser, MainWindowFile),
}

impl FileStep {
    pub fn saved(&self) -> Option<&document::Saved> {
        match self {
            Self::Finished(Ok(FileAction::Saved(saved, _))) => Some(saved),
            Self::Finished(
                Ok(
                    FileAction::Unchanged
                    | FileAction::Changed
                    | FileAction::LayoutReplaced
                    | FileAction::AttemptChanged,
                )
                | Err(_),
            )
            | Self::Choose(..) => None,
        }
    }

    /// Only save-before-replacement needs an observation to carry onward.
    pub fn saved_splits_data(&self) -> Option<&Rc<AutoSplitterData>> {
        match self {
            Self::Finished(Ok(FileAction::Saved(_, SaveEffect::ConfirmedSplits(data)))) => {
                Some(data)
            }
            _ => None,
        }
    }

    /// A stale answer is rejected before writing. A completed write may also
    /// have been overtaken while it was persisting its authorized snapshot.
    pub fn has_newer_splits(&self) -> bool {
        matches!(self, Self::Finished(Ok(FileAction::AttemptChanged)))
            || self.saved().is_some_and(|saved| saved.has_newer_splits())
    }

    /// Save As can make a previously confirmed splits file dirty. Ordinary
    /// layout saves, unlinked runs and unchanged links carry no such effect.
    pub fn relinked_run(&self) -> bool {
        matches!(
            self,
            Self::Finished(Ok(FileAction::Saved(_, SaveEffect::Relinked)))
        )
    }

    pub fn choose(window: &MainWindow, file: MainWindowFile) -> Self {
        Self::Choose(window.file_chooser(file), file)
    }
}

impl MainWindow {
    pub fn new_splits(&mut self) {
        let lang = self
            .config
            .read(|config| Self::configured_language(config, &self.languages.automatic));
        let run = document::default_run(lang);
        {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            timer
                .set_run(run)
                .expect("the default run has a single segment");
            self.reset_saves().replace_document();
        }

        self.config.update(Config::clear_current_splits);
        self.load_run_auto_splitter_state();
        self.config.read(Config::persist);
    }

    pub fn new_layout(&mut self) -> FileAction {
        let layout = {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            self.config.update(|config| {
                config.new_layout(
                    Some(&mut timer),
                    Self::configured_language(config, &self.languages.automatic),
                )
            })
        };

        let action = self.install_layout(layout);
        self.config.read(Config::persist);
        action
    }

    /// Record the size in memory. The document operation commits it together
    /// with the selected paths after all timer and layout borrows have ended.
    fn install_layout(&mut self, mut layout: Layout) -> FileAction {
        let window_size = self.recommended_window_size_for_layout(&mut layout);
        self.shared_layout.replace(layout, window_size);
        self.config.update(|config| {
            config.set_main_window_size(window_size);
        });
        self.size_sync.expect(window_size);
        FileAction::LayoutReplaced
    }

    /// Open starts at the last selection, even if startup could not load it.
    /// Save As uses the source when available. New splits take their filename
    /// from the run, using the same extended category as the web export.
    pub fn file_chooser(&self, file: MainWindowFile) -> FileChooser {
        let (chooser, current) = match file {
            MainWindowFile::Open(Kind::Splits) => (
                FileChooser::open(self.resolve(Label::OpenSplitsTitle)).filter(
                    self.resolve(Label::LiveSplitSplits),
                    &[Kind::Splits.native_extension()],
                ),
                self.config
                    .read(|config| config.last_selected_path(Kind::Splits)),
            ),
            MainWindowFile::Open(Kind::Layout) => (
                FileChooser::open(self.resolve(Label::OpenLayoutTitle)).filter(
                    self.resolve(Label::LiveSplitLayouts),
                    document::LAYOUT_EXTENSIONS,
                ),
                self.config
                    .read(|config| config.last_selected_path(Kind::Layout)),
            ),
            MainWindowFile::SaveSplits(_) => (
                FileChooser::save(
                    self.resolve(Label::SaveSplitsTitle),
                    self.resolve(Label::FileFormat),
                )
                .filter(
                    self.resolve(Label::LiveSplitSplits),
                    &[Kind::Splits.native_extension()],
                ),
                self.config
                    .read(|config| config.save_as_location(Kind::Splits)),
            ),
            // Layouts are only written in the LiveSplit One format.
            MainWindowFile::SaveLayout => (
                FileChooser::save(
                    self.resolve(Label::SaveLayoutTitle),
                    self.resolve(Label::FileFormat),
                )
                .filter(
                    self.resolve(Label::LiveSplitOneLayouts),
                    &[Kind::Layout.native_extension()],
                ),
                self.config
                    .read(|config| config.save_as_location(Kind::Layout)),
            ),
        };

        let mut chooser = chooser
            .filter(self.resolve(Label::AllFiles), &["*"])
            .initial_path(current.as_deref());
        if matches!(file, MainWindowFile::SaveSplits(_)) && self.config.read(Config::splits_are_new)
        {
            let mut name = self
                .timer
                .read()
                .expect("timer lock should not be poisoned")
                .run()
                .extended_file_name(true);
            // An untitled run should leave the filename editable and empty
            // rather than suggesting a file named just ".lss".
            if !name.is_empty() {
                name.push('.');
                name.push_str(Kind::Splits.native_extension());
                chooser.file_name = Some(name);
            }
        }
        chooser
    }

    /// Activate the document and linked layout retained by the open confirmation.
    /// Preparation already finished before this method takes the timer lock.
    pub fn apply_document(&mut self, document: Prepared) -> FileActionResult {
        let action = match document {
            Prepared::Splits(file) => {
                // A default linked layout and the empty-run message both follow
                // the saved language, not a live preview.
                let lang = self
                    .config
                    .read(|config| Self::configured_language(config, &self.languages.automatic));
                let result = {
                    let mut timer = self
                        .timer
                        .write()
                        .expect("timer lock should not be poisoned");
                    let result = self
                        .config
                        .update(|config| config.apply_splits_file(&mut timer, file, lang));
                    if result.is_ok() {
                        self.reset_saves().replace_document();
                    }
                    result
                };

                let layout = result.map_err(|EmptyRun| {
                    FileActionError::new(
                        self.resolve(Label::OpenSplitsFailedTitle),
                        document_errors::empty_run_text(lang),
                    )
                })?;
                self.load_run_auto_splitter_state();
                layout.map_or(FileAction::Changed, |layout| self.install_layout(layout))
            }
            Prepared::Layout(file) => {
                let layout = {
                    let mut timer = self
                        .timer
                        .write()
                        .expect("timer lock should not be poisoned");
                    self.config
                        .update(|config| config.apply_layout_file(Some(&mut timer), file))
                };

                self.install_layout(layout)
            }
        };

        self.config.read(Config::persist);
        Ok(action)
    }

    /// Save the splits where they came from, or ask where if their format
    /// cannot be written back.
    pub fn save_splits(&mut self, save: SplitsSave) -> FileStep {
        let Some(path) = self.config.read(Config::direct_splits_save_path) else {
            // The answer could already be stale when the user pressed Yes.
            // Avoid asking for a destination until the timing choice is valid;
            // capture checks again when the asynchronous chooser returns.
            let timer = self
                .timer
                .read()
                .expect("timer lock should not be poisoned");
            if save
                .times(self.command_sink.attempt_revision(&timer))
                .is_none()
            {
                return FileStep::Finished(Ok(FileAction::AttemptChanged));
            }
            drop(timer);
            return FileStep::choose(self, MainWindowFile::SaveSplits(save));
        };
        FileStep::Finished(self.save_splits_to(path, save))
    }

    pub fn save_splits_to(
        &mut self,
        destination: impl Into<SaveDestination>,
        save: SplitsSave,
    ) -> FileActionResult {
        self.sync_live_auto_splitter_settings_into_timer();

        let mut pending_reset = None;
        let Some(snapshot) = SplitsSnapshot::capture(&self.timer, |timer| {
            pending_reset = self.reset_saves().revision();
            save.times(self.command_sink.attempt_revision(timer))
        }) else {
            return Ok(FileAction::AttemptChanged);
        };

        let effect = match save {
            SplitsSave::Current => SaveEffect::None,
            SplitsSave::Confirmed(..) => {
                SaveEffect::ConfirmedSplits(Rc::new(snapshot.auto_splitter_data()))
            }
        };
        let saved = self.write_splits_snapshot(destination.into(), snapshot, effect)?;
        if let Some(revision) = pending_reset {
            self.reset_saves().acknowledge(revision);
        }
        Ok(saved)
    }

    pub fn reset_saves(&self) -> &ResetSaves {
        self.command_sink.reset_saves()
    }

    /// A Save As panel can outlive the original splits. Only its document
    /// may receive the snapshot or adopt the chosen path.
    pub fn finish_reset_save(
        &self,
        document: ResetSaveDocument,
        path: Option<SaveDestination>,
    ) -> FileStep {
        let Some(mut timer) = self.reset_saves().take(document) else {
            return FileStep::Finished(Ok(false.into()));
        };
        let Some(path) = path else {
            return FileStep::Finished(Ok(false.into()));
        };

        // Runtime settings can change independently. Include them just as a
        // manual save would, without importing any times from the newer attempt.
        if self.sync_live_auto_splitter_settings_into_timer() {
            let live = self
                .timer
                .read()
                .expect("timer lock should not be poisoned");
            if live.run().auto_splitter_settings() != timer.run().auto_splitter_settings() {
                match live.run().stored_auto_splitter_settings() {
                    Ok(settings) => timer.set_stored_auto_splitter_settings(&settings),
                    Err(error) => {
                        return FileStep::Finished(Err(FileActionError::new(
                            self.resolve(Label::SaveSplitsFailedTitle),
                            error,
                        )));
                    }
                }
            }
        }
        let snapshot = SplitsSnapshot::after_reset(&self.timer, timer);
        FileStep::Finished(self.write_splits_snapshot(path, snapshot, SaveEffect::None))
    }

    fn write_splits_snapshot(
        &self,
        path: SaveDestination,
        snapshot: SplitsSnapshot<'_>,
        effect: SaveEffect,
    ) -> FileActionResult {
        snapshot
            .save(path, |path, source| {
                self.config
                    .update(|config| config.record_splits_save(path, source));
            })
            .map(|saved| FileAction::Saved(saved, effect))
            .map_err(|error| {
                FileActionError::new(self.resolve(Label::SaveSplitsFailedTitle), error)
            })
    }

    /// Save the layout where it came from, or ask where if its format cannot
    /// be written back.
    pub fn save_layout(&mut self) -> FileStep {
        let Some(path) = self.config.read(Config::direct_layout_save_path) else {
            return FileStep::choose(self, MainWindowFile::SaveLayout);
        };
        FileStep::Finished(self.write_layout(path.into(), LayoutSave::Current))
    }

    pub fn save_layout_to(&mut self, path: impl Into<SaveDestination>) -> FileActionResult {
        self.write_layout(path.into(), LayoutSave::SaveAs)
    }

    fn write_layout(&self, destination: SaveDestination, mode: LayoutSave) -> FileActionResult {
        let SaveDestination { path, overwrite } = destination;
        let saved = document::Saved::write_layout(&path, &self.shared_layout.settings(), overwrite)
            .map_err(|error| {
                FileActionError::new(self.resolve(Label::SaveLayoutFailedTitle), error)
            })?;

        let action = match mode {
            LayoutSave::Current => saved.into(),
            LayoutSave::SaveAs => {
                // The destination now exists. Compare the link across the core's
                // update so the UI follows its decision even for unlinked runs.
                // Copying a single path is confined to an explicit Save As.
                let mut timer = self
                    .timer
                    .write()
                    .expect("timer lock should not be poisoned");
                let previous = timer.run().linked_layout().cloned();
                timer.layout_path_changed(path.to_str());
                if previous.as_ref() != timer.run().linked_layout() {
                    FileAction::Saved(saved, SaveEffect::Relinked)
                } else {
                    saved.into()
                }
            }
        };

        self.config
            .update(|config| config.record_layout_save(path, self.shared_layout.window_size()));
        self.shared_layout.mark_as_saved();
        Ok(action)
    }
}
