//! Owns the existing timer/run actions and application workflow dispatch methods.
//! File choosers, prompt decisions and runtime implementation stay elsewhere. Callers
//! use the application's established command gate; reset publishes its successful
//! event before optional saving, and comparison/timing preferences keep their order.

use crate::{
    storage::documents as document,
    ui::windows::{
        MainWindowAction, MainWindowDialogState,
        main_window::{FileStep, MainWindow},
    },
    workflows::save_before_action::{ConfirmedWorkflow, SplitsSave, WorkflowReset, WorkflowStep},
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

    /// Remember a named comparison only after the live run accepts it. A
    /// queued selection may refer to a comparison from the previous run.
    pub fn set_current_comparison(&mut self, comparison: String) -> event::Result {
        let event = self
            .timer
            .write()
            .expect("timer lock should not be poisoned")
            .set_current_comparison(comparison.as_str())?;

        // Preference I/O and the caller's eventual wake both run unlocked.
        self.config.update(|config| {
            if config.set_comparison(comparison) {
                config.persist();
            }
        });
        Ok(event)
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

    #[cfg(test)]
    pub fn current_run(&self) -> Run {
        self.timer
            .read()
            .expect("timer lock should not be poisoned")
            .run()
            .clone()
    }

    pub fn main_window_dialog_state(&self) -> MainWindowDialogState {
        self.inspect_documents(false, |state, _| state)
    }

    /// A clean flag and its metadata must come from one timer observation.
    pub fn check_workflow_splits(&self, workflow: ConfirmedWorkflow) -> WorkflowStep {
        self.inspect_documents(workflow.replaces_splits(), |state, run| {
            workflow.check_splits(state, Some(run))
        })
    }

    pub fn check_workflow_layout(
        &self,
        workflow: ConfirmedWorkflow,
        replaces_linked_layout: bool,
    ) -> WorkflowStep {
        let sync_settings = workflow.needs_splits_observation() && self.shared_layout.is_modified();
        self.inspect_documents(sync_settings, |state, run| {
            workflow.check_layout(state, replaces_linked_layout, Some(run))
        })
    }

    fn inspect_documents<T>(
        &self,
        sync_settings: bool,
        inspect: impl FnOnce(MainWindowDialogState, &Run) -> T,
    ) -> T {
        if sync_settings {
            // A module can update its settings map independently of its editor.
            // Publish the current map before reading the outgoing run's dirty
            // flag. Publication uses the same command sink and takes its lock.
            self.sync_live_auto_splitter_settings_into_timer();
        }
        let timer = self
            .timer
            .read()
            .expect("timer lock should not be poisoned");
        let state = MainWindowDialogState {
            attempt: self.command_sink.attempt_revision(&timer),
            current_attempt_has_new_best_times: timer.current_attempt_has_new_best_times(),
            splits_modified: timer.run().has_been_modified(),
            modified_layout: self.shared_layout.modified_revision(),
        };
        inspect(state, timer.run())
    }

    /// Perform `action`, as far as it gets without a path from the user.
    pub fn perform_main_window_action(&mut self, action: MainWindowAction) -> FileStep {
        let result = match action {
            MainWindowAction::NewSplits => {
                self.new_splits();
                Ok(true.into())
            }
            MainWindowAction::SaveSplits(times) => return self.save_splits(times),
            MainWindowAction::NewLayout => {
                self.new_layout();
                Ok(true.into())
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

    /// Return no outcome if the runner's decision was overtaken. A core error
    /// is an attempted reset and still belongs to the original reset requester.
    pub fn perform_reset_action(
        &mut self,
        reset: &WorkflowReset,
        save_splits: bool,
    ) -> Option<(event::Result, FileStep)> {
        if reset.checks_auto_splitter_data() {
            // Sample the module again at the discard boundary: a layout
            // prompt or save may have intervened since the splits decision.
            self.sync_live_auto_splitter_settings_into_timer();
        }
        let result = self.command_sink.reset_if_current(
            |attempt, run| reset.accepts(attempt, run),
            reset.update_times(),
        )?;

        // The web app's save-on-reset persists after the reset event has been
        // applied, so the native port does the same here. Saving the splits is
        // secondary to the actual timer mutation, so the timer event reported
        // back to queued callers reflects the real reset result.
        let saved = if save_splits {
            self.save_splits(SplitsSave::Current)
        } else {
            FileStep::Finished(Ok(false.into()))
        };
        Some((result, saved))
    }

    pub fn replace_run(&mut self, run: Run) -> Result<(), String> {
        let lang = self
            .config
            .read(|config| Self::configured_language(config, &self.automatic_language));
        let mut timer = self
            .timer
            .write()
            .expect("timer lock should not be poisoned");
        document::replace_run(&mut timer, run, lang).map_err(|error| error.to_string())
    }
}
