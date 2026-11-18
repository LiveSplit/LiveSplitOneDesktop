//! Owns existing splits/layout new, open and save operations and the file
//! choosers they need. Showing a chooser, and continuing once it answered,
//! belong to the application, as do prompt sequencing and workflows; geometry
//! and module activation live in sibling implementations. Calls run on the UI
//! thread; preserve lock scopes, live-settings capture, saved flags and resize
//! publication order.

use crate::{
    config::Config,
    document::{self, AttemptTimes, Prepared},
    localization::Label,
    windows::main_window::{
        MainWindow,
        file_action::{FileAction, FileActionError, FileActionResult},
    },
};
use livesplit_core::Layout;
use livesplit_gui::file_chooser::FileChooser;
use std::path::{Path, PathBuf};

/// A main window file operation that continues with a path the user chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainWindowFile {
    OpenSplits,
    OpenLayout,
    /// Save the splits to the chosen path, which they are then saved to.
    SaveSplits(AttemptTimes),
    /// Save the layout to the chosen path, which it is then saved to.
    SaveLayout,
}

/// How far a file operation got without asking the user for a path.
pub enum FileStep {
    Finished(FileActionResult),
    /// The operation continues with [`MainWindow::finish_file`] once the user
    /// chose a path in this chooser.
    Choose(FileChooser, MainWindowFile),
}

impl FileStep {
    pub fn saved(&self) -> Option<&document::Saved> {
        match self {
            Self::Finished(Ok(FileAction::Saved(saved))) => Some(saved),
            Self::Finished(Ok(FileAction::Unchanged | FileAction::Changed) | Err(_))
            | Self::Choose(..) => None,
        }
    }

    pub fn choose(window: &MainWindow, file: MainWindowFile) -> Self {
        Self::Choose(window.file_chooser(file), file)
    }
}

impl MainWindow {
    pub fn new_splits(&mut self) {
        let mut timer = self
            .timer
            .write()
            .expect("timer lock should not be poisoned");
        self.config.update(|config| {
            config.new_splits(
                &mut timer,
                Self::configured_language(config, &self.automatic_language),
            )
        });
        drop(timer);
        self.load_run_auto_splitter_state();
    }

    pub fn new_layout(&mut self) {
        let mut layout = {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            self.config.update(|config| {
                config.new_layout(
                    Some(&mut timer),
                    Self::configured_language(config, &self.automatic_language),
                )
            })
        };

        let window_size = self.recommended_window_size_for_layout(&mut layout);
        self.shared_layout.replace(layout, window_size);
        self.config.update(|config| {
            if config.set_main_window_size(window_size) {
                config.persist();
            }
        });
        self.pending_programmatic_resize = Some(window_size);
    }

    /// The chooser for `file`, starting at the current document, whose name
    /// a save suggests.
    pub fn file_chooser(&self, file: MainWindowFile) -> FileChooser {
        let (chooser, current) = match file {
            MainWindowFile::OpenSplits => (
                FileChooser::open(self.resolve(Label::OpenSplitsTitle))
                    .filter(self.resolve(Label::LiveSplitSplits), &["lss"]),
                self.config.read(Config::current_splits_path),
            ),
            MainWindowFile::OpenLayout => (
                FileChooser::open(self.resolve(Label::OpenLayoutTitle))
                    .filter(self.resolve(Label::LiveSplitLayouts), &["lsl", "ls1l"]),
                self.config.read(Config::current_layout_path),
            ),
            MainWindowFile::SaveSplits(_) => (
                FileChooser::save(
                    self.resolve(Label::SaveSplitsTitle),
                    self.resolve(Label::FileFormat),
                )
                .filter(self.resolve(Label::LiveSplitSplits), &["lss"]),
                self.config.read(Config::current_splits_path),
            ),
            // Layouts are only written in the LiveSplit One format.
            MainWindowFile::SaveLayout => (
                FileChooser::save(
                    self.resolve(Label::SaveLayoutTitle),
                    self.resolve(Label::FileFormat),
                )
                .filter(self.resolve(Label::LiveSplitOneLayouts), &["ls1l"]),
                self.config.read(Config::current_layout_path),
            ),
        };

        chooser
            .filter(self.resolve(Label::AllFiles), &["*"])
            .initial_path(current.as_deref())
    }

    /// Continue `file` with the path the user chose.
    pub fn finish_file(&mut self, file: MainWindowFile, path: PathBuf) -> FileActionResult {
        match file {
            MainWindowFile::OpenSplits => self.load_splits(path),
            MainWindowFile::OpenLayout => self.load_layout(&path),
            MainWindowFile::SaveSplits(times) => self.save_splits_to(path, times),
            MainWindowFile::SaveLayout => self.save_layout_to(path),
        }
    }

    pub fn load_splits(&mut self, path: PathBuf) -> FileActionResult {
        let result = {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            self.config.update(|config| {
                config.open_splits(
                    &mut timer,
                    path,
                    Self::configured_language(config, &self.automatic_language),
                )
            })
        };

        self.finish_splits_load(result)
    }

    /// Activate the file snapshot retained by an external-open confirmation.
    /// Preparation already finished before this method takes the timer lock.
    pub fn apply_document(&mut self, document: Prepared) -> FileActionResult {
        match document {
            Prepared::Splits(file) => {
                let result = {
                    let mut timer = self
                        .timer
                        .write()
                        .expect("timer lock should not be poisoned");
                    self.config.update(|config| {
                        config.apply_splits_file(
                            &mut timer,
                            file,
                            Self::configured_language(config, &self.automatic_language),
                        )
                    })
                };

                self.finish_splits_load(result)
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

                self.finish_layout_load(Ok(layout))
            }
        }
    }

    fn finish_splits_load(&mut self, result: document::Result<Option<Layout>>) -> FileActionResult {
        match result {
            Ok(Some(mut layout)) => {
                self.load_run_auto_splitter_state();
                let window_size = self.recommended_window_size_for_layout(&mut layout);
                self.shared_layout.replace(layout, window_size);
                self.config.update(|config| {
                    if config.set_main_window_size(window_size) {
                        config.persist();
                    }
                });
                self.pending_programmatic_resize = Some(window_size);
                Ok(true.into())
            }
            Ok(None) => {
                self.load_run_auto_splitter_state();
                Ok(true.into())
            }
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::OpenSplitsFailedTitle),
                error,
            )),
        }
    }

    pub fn load_layout(&mut self, path: &Path) -> FileActionResult {
        let result = {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            self.config
                .update(|config| config.open_layout(Some(&mut timer), path))
        };

        self.finish_layout_load(result)
    }

    fn finish_layout_load(&mut self, result: document::Result<Layout>) -> FileActionResult {
        match result {
            Ok(mut layout) => {
                let window_size = self.recommended_window_size_for_layout(&mut layout);
                self.shared_layout.replace(layout, window_size);
                self.config.update(|config| {
                    if config.set_main_window_size(window_size) {
                        config.persist();
                    }
                });
                self.pending_programmatic_resize = Some(window_size);
                Ok(true.into())
            }
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::OpenLayoutFailedTitle),
                error,
            )),
        }
    }

    /// Save the splits where they came from, or ask where if their format
    /// cannot be written back.
    pub fn save_splits(&mut self, times: AttemptTimes) -> FileStep {
        if !self.config.read(Config::can_directly_save_splits) {
            return FileStep::choose(self, MainWindowFile::SaveSplits(times));
        }

        self.sync_live_auto_splitter_settings_into_timer();

        let result = {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            self.config
                .update(|config| config.save_splits(&mut timer, times))
        };

        FileStep::Finished(match result {
            Ok(saved) => Ok(FileAction::saved(saved)),
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::SaveSplitsFailedTitle),
                error,
            )),
        })
    }

    fn save_splits_to(&mut self, path: PathBuf, times: AttemptTimes) -> FileActionResult {
        self.sync_live_auto_splitter_settings_into_timer();

        let result = {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            self.config
                .update(|config| config.save_splits_as(&mut timer, path, times))
        };

        match result {
            Ok(saved) => Ok(FileAction::Saved(saved)),
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::SaveSplitsFailedTitle),
                error,
            )),
        }
    }

    /// Save the layout where it came from, or ask where if its format cannot
    /// be written back.
    pub fn save_layout(&mut self) -> FileStep {
        if !self.config.read(Config::can_directly_save_layout) {
            return FileStep::choose(self, MainWindowFile::SaveLayout);
        }

        let result = self.config.update(|config| {
            config.save_layout(
                self.shared_layout.settings(),
                self.shared_layout.window_size(),
            )
        });

        FileStep::Finished(match result {
            Ok(saved) => {
                self.shared_layout.mark_as_saved();
                Ok(FileAction::saved(saved))
            }
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::SaveLayoutFailedTitle),
                error,
            )),
        })
    }

    fn save_layout_to(&mut self, path: PathBuf) -> FileActionResult {
        let settings = self.shared_layout.settings();

        let result = {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            self.config.update(|config| {
                config.save_layout_as(&mut timer, settings, self.shared_layout.window_size(), path)
            })
        };

        match result {
            Ok(saved) => {
                self.shared_layout.mark_as_saved();
                Ok(FileAction::Saved(saved))
            }
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::SaveLayoutFailedTitle),
                error,
            )),
        }
    }
}
