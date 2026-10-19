//! Application windows and their shared construction, event and workflow contracts.
//!
//! Concrete widget implementations live in child modules; the GUI runtime owns
//! native windows and popup lifetimes. Callers use unique window keys and maintain
//! acyclic owner links while routing these contracts on the UI thread.

use livesplit_gui::FrameRequest;

mod about_window;
mod catalog_error_text;
mod editor_common;
mod layout_editor_window;
mod main_window;
mod message_dialog_window;
mod settings_table;
mod settings_window;
mod splits_editor_window;
mod text_prompt_dialog_window;

use livesplit_gui::{
    AccessibilityTreeState, FontContext, GuiResult, ImeCursorArea, WindowDefinition, WindowKey,
    accesskit::ActionRequest,
    skia_safe::Canvas,
    widgets::{WidgetEvent, WidgetUpdate},
    winit::{cursor::CursorIcon, dpi::LogicalSize, window::Theme},
};

use livesplit_core::{
    Lang, Run,
    run::editor::cleaning::{CleanUp as SumOfBestCleanUp, SumOfBestCleaner},
};

pub use crate::platform::window_icon::with_main_window_icon;
pub use about_window::AboutWindow;
pub use layout_editor_window::LayoutEditorWindow;
pub use main_window::MainWindow;
pub(crate) use main_window::MainWindowLanguageInputs;
pub use message_dialog_window::MessageDialogWindow;
pub use settings_window::SettingsWindow;
pub(crate) use settings_window::{SettingsWindowLanguageInputs, SettingsWindowThemeInputs};
pub use splits_editor_window::SplitsEditorWindow;
pub(crate) use splits_editor_window::SplitsEditorWindowUiInputs;
pub use text_prompt_dialog_window::TextPromptDialogWindow;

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

/// Command-independent window presentation and input queries.
///
/// Content stays on the UI thread; callers supply live theme/font inputs and
/// finish mutable borrows before applying effects that can close the window.
pub(crate) trait WindowContent {
    /// Describe the window using the application's live native-theme input.
    /// `None` follows the OS; undecorated content may retain its native default.
    /// Callers resupply the value on enumeration rather than caching a preview.
    fn definition(&self, theme: Option<Theme>) -> WindowDefinition;

    fn frame_request(&self) -> FrameRequest {
        FrameRequest::default()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        render_state: livesplit_gui::widgets::RenderState,
    ) -> GuiResult<Option<LogicalSize<f64>>>;

    fn ime_allowed(&self) -> bool;

    fn ime_cursor_area(&self) -> Option<ImeCursorArea>;

    fn cursor_icon(&self) -> CursorIcon {
        CursorIcon::Default
    }

    fn resized(&mut self, _size: LogicalSize<f64>, _scale_factor: f64) -> bool {
        false
    }

    fn scale_factor_changed(&mut self, _size: LogicalSize<f64>, _scale_factor: f64) -> bool {
        false
    }

    fn theme_changed(&mut self) {}

    fn accessibility_tree(
        &mut self,
        _window_title: &str,
        _fonts: &FontContext,
        _width: f32,
        _height: f32,
    ) -> GuiResult<AccessibilityTreeState>;
}

/// Window-local event results, kept typed until the application ownership boundary.
/// Presentation queries do not need to know which commands this content produces.
pub(crate) trait WindowWidget: WindowContent {
    type Command;

    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Self::Command>;

    fn popup_state_changed(&mut self) -> WidgetUpdate<Self::Command> {
        WidgetUpdate::none()
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<Self::Command>;
}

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
