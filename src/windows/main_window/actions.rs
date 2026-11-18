//! Owns the existing timer/run actions and application workflow dispatch methods.
//! File choosers, prompt decisions and runtime implementation stay elsewhere. Callers
//! use the application's established command gate; reset publishes its successful
//! event before optional saving, and comparison/timing preferences keep their order.

use crate::{
    document::AttemptTimes,
    windows::{
        MainWindowAction, MainWindowDialogState,
        main_window::{FileStep, MainWindow, MainWindowFile},
    },
};
use livesplit_core::{
    Run, TimingMethod,
    event::{self, CommandSink},
};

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

    pub fn current_run(&self) -> Run {
        self.timer
            .read()
            .expect("timer lock should not be poisoned")
            .run()
            .clone()
    }

    pub fn main_window_dialog_state(&self) -> MainWindowDialogState {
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

    /// Perform `action`, as far as it gets without a path from the user.
    pub fn perform_main_window_action(&mut self, action: MainWindowAction) -> FileStep {
        let result = match action {
            MainWindowAction::NewSplits => {
                self.new_splits();
                Ok(true.into())
            }
            MainWindowAction::OpenSplits => {
                return FileStep::choose(self, MainWindowFile::OpenSplits);
            }
            MainWindowAction::SaveSplits(times) => return self.save_splits(times),
            MainWindowAction::NewLayout => {
                self.new_layout();
                Ok(true.into())
            }
            MainWindowAction::OpenLayout => {
                return FileStep::choose(self, MainWindowFile::OpenLayout);
            }
            MainWindowAction::SaveLayout => return self.save_layout(),
            MainWindowAction::PreviousComparison => {
                self.switch_to_previous_comparison();
                Ok(true.into())
            }
            MainWindowAction::NextComparison => {
                self.switch_to_next_comparison();
                Ok(true.into())
            }
            MainWindowAction::SetComparison(comparison) => {
                self.set_current_comparison(comparison);
                Ok(true.into())
            }
            MainWindowAction::ToggleTimingMethod => {
                self.toggle_timing_method();
                Ok(true.into())
            }
            MainWindowAction::SetTimingMethod(timing_method) => {
                self.set_current_timing_method(timing_method);
                Ok(true.into())
            }
        };

        FileStep::Finished(result)
    }

    pub fn perform_reset_action(
        &mut self,
        update_times: bool,
        save_splits: bool,
    ) -> (event::Result, FileStep) {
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
            self.save_splits(AttemptTimes::Include)
        } else {
            FileStep::Finished(Ok(false.into()))
        };
        (result, saved)
    }

    pub fn replace_run(&mut self, run: Run) -> Result<(), String> {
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
