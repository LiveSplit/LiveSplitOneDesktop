//! Owns the existing timer/run actions and application workflow dispatch methods.
//! File dialogs, prompt decisions and runtime implementation stay elsewhere. Callers
//! use the application's established command gate; reset publishes its successful
//! event before optional saving, and comparison/timing preferences keep their order.

use livesplit_core::{
    Run, TimingMethod,
    event::{self, CommandSink},
};

use super::{FileActionResult, MainWindow};
use crate::windows::{MainWindowAction, MainWindowDialogState};

impl MainWindow {
    fn switch_to_previous_comparison(&mut self) {
        drop(self.timer.switch_to_previous_comparison());
        let comparison = self
            .timer
            .read()
            .expect("timer lock should not be poisoned")
            .current_comparison()
            .to_owned();
        self.config.update(|config| {
            if config.set_comparison(comparison) {
                config.persist();
            }
        });
    }

    fn switch_to_next_comparison(&mut self) {
        drop(self.timer.switch_to_next_comparison());
        let comparison = self
            .timer
            .read()
            .expect("timer lock should not be poisoned")
            .current_comparison()
            .to_owned();
        self.config.update(|config| {
            if config.set_comparison(comparison) {
                config.persist();
            }
        });
    }

    fn set_current_comparison(&mut self, comparison: String) {
        drop(self.timer.set_current_comparison(comparison.clone().into()));
        self.config.update(|config| {
            if config.set_comparison(comparison) {
                config.persist();
            }
        });
    }

    fn toggle_timing_method(&mut self) {
        drop(self.timer.toggle_timing_method());
        let timing_method = self
            .timer
            .read()
            .expect("timer lock should not be poisoned")
            .current_timing_method();
        self.config.update(|config| {
            if config.set_timing_method(timing_method) {
                config.persist();
            }
        });
    }

    fn set_current_timing_method(&mut self, timing_method: TimingMethod) {
        drop(self.timer.set_current_timing_method(timing_method));
        self.config.update(|config| {
            if config.set_timing_method(timing_method) {
                config.persist();
            }
        });
    }

    pub(crate) fn current_run(&self) -> Run {
        self.timer
            .read()
            .expect("timer lock should not be poisoned")
            .run()
            .clone()
    }

    pub(crate) fn main_window_dialog_state(&self) -> MainWindowDialogState {
        let timer = self
            .timer
            .read()
            .expect("timer lock should not be poisoned");
        MainWindowDialogState {
            current_attempt_has_new_best_times: timer.current_attempt_has_new_best_times(),
            splits_modified: timer.run().has_been_modified(),
            layout_modified: self.shared_layout.is_modified(),
        }
    }

    pub(crate) fn perform_main_window_action(
        &mut self,
        action: MainWindowAction,
    ) -> FileActionResult {
        match action {
            MainWindowAction::NewSplits => {
                self.new_splits();
                Ok(true)
            }
            MainWindowAction::OpenSplits => self.open_splits(),
            MainWindowAction::SaveSplits => self.save_splits(),
            MainWindowAction::NewLayout => {
                self.new_layout();
                Ok(true)
            }
            MainWindowAction::OpenLayout => self.open_layout(),
            MainWindowAction::SaveLayout => self.save_layout(),
            MainWindowAction::PreviousComparison => {
                self.switch_to_previous_comparison();
                Ok(true)
            }
            MainWindowAction::NextComparison => {
                self.switch_to_next_comparison();
                Ok(true)
            }
            MainWindowAction::SetComparison(comparison) => {
                self.set_current_comparison(comparison);
                Ok(true)
            }
            MainWindowAction::ToggleTimingMethod => {
                self.toggle_timing_method();
                Ok(true)
            }
            MainWindowAction::SetTimingMethod(timing_method) => {
                self.set_current_timing_method(timing_method);
                Ok(true)
            }
        }
    }

    pub(crate) fn perform_reset_action(
        &mut self,
        update_times: bool,
        save_splits: bool,
    ) -> (event::Result, FileActionResult) {
        let mut timer = self
            .timer
            .write()
            .expect("timer lock should not be poisoned");
        let result = timer.reset(update_times);
        if let Ok(event) = result {
            // Reset bypasses the command sink while the app resolves prompts.
            // Capture it here only after a successful reset, before saving or
            // opening another run can change the timer used for the upload.
            self.command_sink.the_run().handle_event(event, &timer);
        }
        drop(timer);
        // The web app's save-on-reset persists after the reset event has been
        // applied, so the native port does the same here. Saving the splits is
        // secondary to the actual timer mutation, so the timer event reported
        // back to queued callers reflects the real reset result.
        let saved = if save_splits {
            self.save_splits()
        } else {
            Ok(false)
        };
        (result, saved)
    }

    pub(crate) fn replace_run(&mut self, run: Run) -> Result<(), String> {
        let mut timer = self
            .timer
            .write()
            .expect("timer lock should not be poisoned");
        self.config
            .update(|config| {
                config.replace_run(
                    &mut timer,
                    run,
                    Self::configured_language(config, &self.automatic_language),
                )
            })
            .map_err(|error| error.to_string())
    }
}
