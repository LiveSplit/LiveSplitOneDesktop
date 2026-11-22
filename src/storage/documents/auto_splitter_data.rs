//! The splits-file fields an auto splitter can edit without advancing the
//! attempt. Workflows capture them at a save decision and compare them before
//! discarding the run. Timing choices and the runtime's live settings map
//! belong to their respective owners.

use livesplit_core::Run;

/// The stored settings XML and permanent variables, in the order core saves
/// them. Temporary display variables never participate in a save decision.
pub struct AutoSplitterData {
    settings: Box<str>,
    variables: Vec<(Box<str>, Box<str>)>,
}

impl AutoSplitterData {
    /// Copy only the fields needed across an asynchronous decision. Attempt
    /// history, segment data and the live clock have their own save handling.
    pub fn capture(run: &Run) -> Self {
        Self {
            settings: run.auto_splitter_settings().into(),
            variables: permanent_variables(run)
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
        }
    }

    /// Compare borrowed values under the timer lock. Reads and variable
    /// updates during ordinary timer operation need no bookkeeping.
    pub fn matches(&self, run: &Run) -> bool {
        self.settings.as_ref() == run.auto_splitter_settings()
            && self
                .variables
                .iter()
                .map(|(name, value)| (name.as_ref(), value.as_ref()))
                .eq(permanent_variables(run))
    }
}

fn permanent_variables(run: &Run) -> impl Iterator<Item = (&str, &str)> {
    run.metadata()
        .custom_variables()
        .filter(|(_, variable)| variable.is_permanent)
        .map(|(name, variable)| (name, variable.value.as_str()))
}
