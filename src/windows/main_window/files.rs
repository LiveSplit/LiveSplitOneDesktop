//! Owns existing splits/layout new, open and save operations and their dialogs.
//! Prompt sequencing remains with application workflows, while geometry and module
//! activation live in sibling implementations. Calls run on the UI thread; preserve
//! lock scopes, live-settings capture, saved flags and resize publication order.

use crate::{
    config::Config,
    document::{self, Prepared},
    file_dialog,
    localization::Label,
    windows::main_window::{
        MainWindow,
        file_action::{FileActionError, FileActionResult},
    },
};
use livesplit_core::Layout;
use rfd::FileDialog;
use std::path::{Path, PathBuf};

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

    pub fn open_splits(&mut self) -> FileActionResult {
        let current_splits_path = self.config.read(Config::current_splits_path);
        let path = self.with_native_file_dialog(|| {
            file_dialog::with_initial_path(
                FileDialog::new()
                    .set_title(self.resolve(Label::OpenSplitsTitle))
                    .add_filter(self.resolve(Label::LiveSplitSplits), &["lss"])
                    .add_filter(self.resolve(Label::AllFiles), &["*"]),
                current_splits_path.as_deref(),
            )
            .pick_file()
        });
        let Some(path) = path else {
            return Ok(false);
        };

        self.load_splits(path)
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
                Ok(true)
            }
            Ok(None) => {
                self.load_run_auto_splitter_state();
                Ok(true)
            }
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::OpenSplitsFailedTitle),
                error,
            )),
        }
    }

    pub fn open_layout(&mut self) -> FileActionResult {
        let current_layout_path = self.config.read(Config::current_layout_path);
        let path = self.with_native_file_dialog(|| {
            file_dialog::with_initial_path(
                FileDialog::new()
                    .set_title(self.resolve(Label::OpenLayoutTitle))
                    .add_filter(self.resolve(Label::LiveSplitLayouts), &["lsl", "ls1l"])
                    .add_filter(self.resolve(Label::AllFiles), &["*"]),
                current_layout_path.as_deref(),
            )
            .pick_file()
        });
        let Some(path) = path else {
            return Ok(false);
        };

        self.load_layout(&path)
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
                Ok(true)
            }
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::OpenLayoutFailedTitle),
                error,
            )),
        }
    }

    pub fn save_splits(&mut self) -> FileActionResult {
        if !self.config.read(Config::can_directly_save_splits) {
            return self.save_splits_as();
        }

        self.sync_live_auto_splitter_settings_into_timer();

        let result = {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            self.config.update(|config| config.save_splits(&mut timer))
        };

        match result {
            Ok(()) => Ok(true),
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::SaveSplitsFailedTitle),
                error,
            )),
        }
    }

    pub fn save_splits_as(&mut self) -> FileActionResult {
        let current_splits_path = self.config.read(Config::current_splits_path);
        let path = self.with_native_file_dialog(|| {
            file_dialog::with_initial_path(
                FileDialog::new()
                    .set_title(self.resolve(Label::SaveSplitsTitle))
                    .add_filter(self.resolve(Label::LiveSplitSplits), &["lss"])
                    .add_filter(self.resolve(Label::AllFiles), &["*"]),
                current_splits_path.as_deref(),
            )
            .save_file()
        });
        let Some(path) = path else {
            return Ok(false);
        };

        self.sync_live_auto_splitter_settings_into_timer();

        let result = {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            self.config
                .update(|config| config.save_splits_as(&mut timer, path))
        };

        match result {
            Ok(()) => Ok(true),
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::SaveSplitsFailedTitle),
                error,
            )),
        }
    }

    pub fn save_layout(&mut self) -> FileActionResult {
        if !self.config.read(Config::can_directly_save_layout) {
            return self.save_layout_as();
        }

        let result = self.config.update(|config| {
            config.save_layout(
                self.shared_layout.settings(),
                self.shared_layout.window_size(),
            )
        });

        match result {
            Ok(()) => {
                self.shared_layout.mark_as_saved();
                Ok(true)
            }
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::SaveLayoutFailedTitle),
                error,
            )),
        }
    }

    pub fn save_layout_as(&mut self) -> FileActionResult {
        let current_layout_path = self.config.read(Config::current_layout_path);
        let path = self.with_native_file_dialog(|| {
            file_dialog::with_initial_path(
                FileDialog::new()
                    .set_title(self.resolve(Label::SaveLayoutTitle))
                    .add_filter(self.resolve(Label::LiveSplitOneLayouts), &["ls1l"])
                    .add_filter(self.resolve(Label::AllFiles), &["*"]),
                current_layout_path.as_deref(),
            )
            .save_file()
        });
        let Some(path) = path else {
            return Ok(false);
        };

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
            Ok(()) => {
                self.shared_layout.mark_as_saved();
                Ok(true)
            }
            Err(error) => Err(FileActionError::new(
                self.resolve(Label::SaveLayoutFailedTitle),
                error,
            )),
        }
    }
}
