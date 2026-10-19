//! Application windows and their shared construction, event and workflow contracts.
//!
//! Concrete widget implementations live in child modules; the GUI runtime owns
//! native windows and popup lifetimes. Callers use unique window keys and maintain
//! acyclic owner links while routing these contracts on the UI thread.

mod about_window;
mod catalog_error_text;
mod dialog_shell;
mod editor_common;
mod layout_editor_window;
mod main_window;
mod message_dialog_window;
mod settings_table;
mod settings_window;
mod splits_editor_window;
mod text_prompt_dialog_window;

use livesplit_gui::{
    AccessibilityTreeState, FontContext, GuiResult, WindowDefinition, WindowKey,
    winit::window::Theme,
};

use livesplit_core::{
    Lang, Run,
    run::editor::cleaning::{CleanUp as SumOfBestCleanUp, SumOfBestCleaner},
};

pub use crate::platform::window_icon::with_main_window_icon;
pub(crate) use about_window::AboutWindow;
pub(crate) use layout_editor_window::LayoutEditorWindow;
pub(crate) use main_window::MainWindowLanguageInputs;
pub(crate) use main_window::{MainWindow, finish_file_action};
pub(crate) use message_dialog_window::MessageDialogWindow;
pub(crate) use settings_window::SettingsWindow;
pub(crate) use settings_window::{SettingsWindowLanguageInputs, SettingsWindowThemeInputs};
pub(crate) use splits_editor_window::SplitsEditorWindow;
pub(crate) use splits_editor_window::SplitsEditorWindowUiInputs;
pub(crate) use text_prompt_dialog_window::TextPromptDialogWindow;

pub const MAIN_WINDOW_KEY: WindowKey = WindowKey::new(1);
pub const SPLITS_EDITOR_WINDOW_KEY: WindowKey = WindowKey::new(2);
pub const LAYOUT_EDITOR_WINDOW_KEY: WindowKey = WindowKey::new(3);
pub const SETTINGS_WINDOW_KEY: WindowKey = WindowKey::new(4);
pub const ABOUT_WINDOW_KEY: WindowKey = WindowKey::new(5);
pub const FIRST_DIALOG_WINDOW_KEY_RAW: u64 = 10_000;

pub use crate::window_commands::{
    DialogButtonConfig, DialogButtonLabel, MainWindowAction, MainWindowDialogState,
    MainWindowWorkflow, MainWindowWorkflowState, MessageDialogKind, QuestionDialogConfig,
    SumOfBestCleaningDecision, TextPromptDialogConfig, TextPromptSubmit,
};

#[derive(Default)]
pub struct SumOfBestCleaningState {
    initial_run: Option<Run>,
    pub decisions: Vec<bool>,
    pub current: Option<(String, SumOfBestCleanUp)>,
    pub saw_any_potential_clean_up: bool,
}

impl SumOfBestCleaningState {
    pub fn next(&mut self, run: &Run, lang: Lang) -> Option<(String, SumOfBestCleanUp)> {
        // The public cleaner borrows its run and its tokens have no equality
        // implementation. Replay decisions against a frozen snapshot to resume
        // across asynchronous dialogs without self-references or comparing
        // localized descriptions. Replaying accepted removals also preserves
        // the cleaner's traversal when a removal affects later predictions.
        // This work happens only on dialog responses, never on frame updates.
        let mut replay = self.initial_run.get_or_insert_with(|| run.clone()).clone();
        let mut cleaner = SumOfBestCleaner::new(&mut replay, lang);
        for &apply in &self.decisions {
            let potential = cleaner.next_potential_clean_up()?;
            if apply {
                let clean_up = potential.into();
                cleaner.apply(clean_up);
            }
        }
        let potential = cleaner.next_potential_clean_up()?;
        Some((potential.to_string(), potential.into()))
    }
}

/// Application definition and fallible, windowless accessibility construction.
/// Runtime queries and local event results use the shared GUI content contracts;
/// callers publish the live theme before enumerating native definitions.
pub(crate) trait WindowContent: livesplit_gui::WindowPresentation {
    /// Describe the window using the application's live native-theme input.
    /// `None` follows the OS; undecorated content may retain its native default.
    /// Callers resupply the value on enumeration rather than caching a preview.
    fn definition(&self, theme: Option<Theme>) -> WindowDefinition;
    fn accessibility_tree(
        &mut self,
        _window_title: &str,
        _fonts: &FontContext,
        _width: f32,
        _height: f32,
    ) -> GuiResult<AccessibilityTreeState>;
}

pub(crate) use livesplit_gui::WindowContent as WindowWidget;

#[cfg(test)]
mod cleaning_tests {
    use super::*;
    use livesplit_core::{Segment, Time, TimeSpan};

    #[test]
    fn replay_retains_skipped_entries_after_applying_later_cleanup() {
        let mut run = Run::new();
        for name in ["A", "B"] {
            let mut segment = Segment::new(name);
            segment.set_best_segment_time(
                Time::new().with_real_time(Some(TimeSpan::from_seconds(10.0))),
            );
            run.push_segment(segment);
        }
        for (attempt, duration) in [(1, 5.0), (2, 6.0)] {
            run.segment_mut(0)
                .segment_history_mut()
                .insert(attempt, Time::new());
            run.segment_mut(1).segment_history_mut().insert(
                attempt,
                Time::new().with_real_time(Some(TimeSpan::from_seconds(duration))),
            );
        }
        let mut state = SumOfBestCleaningState::default();
        let first = state.next(&run, Lang::English).unwrap();
        state.decisions.push(false);
        let second = state.next(&run, Lang::English).unwrap();
        assert_ne!(first.0, second.0);
        SumOfBestCleaner::new(&mut run, Lang::English).apply(second.1);
        state.decisions.push(true);
        assert!(state.next(&run, Lang::English).is_none());
        assert!(run.segment(1).segment_history().get(1).is_some());
        assert!(run.segment(1).segment_history().get(2).is_none());
    }
}
