//! Owns existing splits/layout new, open and save operations and their dialogs.
//! Prompt sequencing remains with application workflows, while geometry and module
//! activation live in sibling implementations. Calls run on the UI thread; preserve
//! lock scopes, live-settings capture, saved flags and resize publication order.

use super::MainWindow;
use crate::{config::Config, file_dialog, localization::Label};

impl MainWindow {
    pub(super) fn new_splits(&mut self) {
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

    pub(super) fn new_layout(&mut self) {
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

    pub(super) fn open_splits(&mut self) -> bool {
        let current_splits_path = self.config.read(Config::current_splits_path);
        let Some(path) = file_dialog::with_initial_path(
            rfd::FileDialog::new()
                .set_title(self.resolve(Label::OpenSplitsTitle))
                .add_filter(self.resolve(Label::LiveSplitSplits), &["lss"])
                .add_filter(self.resolve(Label::AllFiles), &["*"]),
            current_splits_path.as_deref(),
        )
        .pick_file() else {
            return false;
        };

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
                true
            }
            Ok(None) => {
                self.load_run_auto_splitter_state();
                true
            }
            Err(error) => {
                self.queue_error_dialog(
                    self.resolve(Label::OpenSplitsFailedTitle),
                    &error.to_string(),
                );
                false
            }
        }
    }

    pub(super) fn open_layout(&mut self) -> bool {
        let current_layout_path = self.config.read(Config::current_layout_path);
        let Some(path) = file_dialog::with_initial_path(
            rfd::FileDialog::new()
                .set_title(self.resolve(Label::OpenLayoutTitle))
                .add_filter(self.resolve(Label::LiveSplitLayouts), &["lsl", "ls1l"])
                .add_filter(self.resolve(Label::AllFiles), &["*"]),
            current_layout_path.as_deref(),
        )
        .pick_file() else {
            return false;
        };

        let result = {
            let mut timer = self
                .timer
                .write()
                .expect("timer lock should not be poisoned");
            self.config
                .update(|config| config.open_layout(Some(&mut timer), &path))
        };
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
                true
            }
            Err(error) => {
                self.queue_error_dialog(
                    self.resolve(Label::OpenLayoutFailedTitle),
                    &error.to_string(),
                );
                false
            }
        }
    }

    pub(super) fn save_splits(&mut self) -> bool {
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
            Ok(()) => true,
            Err(error) => {
                self.queue_error_dialog(
                    self.resolve(Label::SaveSplitsFailedTitle),
                    &error.to_string(),
                );
                false
            }
        }
    }

    pub(super) fn save_splits_as(&mut self) -> bool {
        let current_splits_path = self.config.read(Config::current_splits_path);
        let Some(path) = file_dialog::with_initial_path(
            rfd::FileDialog::new()
                .set_title(self.resolve(Label::SaveSplitsTitle))
                .add_filter(self.resolve(Label::LiveSplitSplits), &["lss"])
                .add_filter(self.resolve(Label::AllFiles), &["*"]),
            current_splits_path.as_deref(),
        )
        .save_file() else {
            return false;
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
            Ok(()) => true,
            Err(error) => {
                self.queue_error_dialog(
                    self.resolve(Label::SaveSplitsFailedTitle),
                    &error.to_string(),
                );
                false
            }
        }
    }

    pub(super) fn save_layout(&mut self) -> bool {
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
                true
            }
            Err(error) => {
                self.queue_error_dialog(
                    self.resolve(Label::SaveLayoutFailedTitle),
                    &error.to_string(),
                );
                false
            }
        }
    }

    pub(super) fn save_layout_as(&mut self) -> bool {
        let current_layout_path = self.config.read(Config::current_layout_path);
        let Some(path) = file_dialog::with_initial_path(
            rfd::FileDialog::new()
                .set_title(self.resolve(Label::SaveLayoutTitle))
                .add_filter(self.resolve(Label::LiveSplitOneLayouts), &["ls1l"])
                .add_filter(self.resolve(Label::AllFiles), &["*"]),
            current_layout_path.as_deref(),
        )
        .save_file() else {
            return false;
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
                true
            }
            Err(error) => {
                self.queue_error_dialog(
                    self.resolve(Label::SaveLayoutFailedTitle),
                    &error.to_string(),
                );
                false
            }
        }
    }
}
