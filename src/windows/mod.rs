//! Application windows and their shared construction, event and workflow contracts.
//!
//! Concrete widget implementations live in child modules; the GUI runtime owns
//! native windows and popup lifetimes. Callers use unique window keys and maintain
//! acyclic owner links while routing these contracts on the UI thread.

use livesplit_gui::FrameRequest;
use std::path::PathBuf;

mod about_window;
mod editor_common;
mod layout_editor_window;
mod main_window;
mod message_dialog_window;
mod settings_table;
mod settings_window;
mod splits_editor_window;
mod text_prompt_dialog_window;

use livesplit_gui::{
    AccessibilityTreeState, GuiResult, ImeCursorArea, WindowDefinition, WindowKey,
    accesskit::ActionRequest,
    skia_safe::{Canvas, FontMgr},
    widgets::{WidgetEvent, WidgetUpdate},
    winit::{
        cursor::CursorIcon,
        dpi::LogicalSize,
        icon::Icon,
        window::{Theme, WindowAttributes},
    },
};

use livesplit_core::{
    HotkeyConfig, Lang, Run, TimingMethod,
    run::editor::cleaning::{CleanUp as SumOfBestCleanUp, SumOfBestCleaner},
};

#[cfg(target_os = "windows")]
use livesplit_gui::winit::platform::windows::WinIcon;

#[cfg(not(target_os = "windows"))]
use crate::app_icon;
#[cfg(not(target_os = "windows"))]
use livesplit_gui::winit::icon::RgbaIcon;

use crate::{
    appearance::{ThemePreference, current_theme_preference},
    timer_command_sink::ResetRequestCompletion,
};

pub use about_window::AboutWindow;
pub use layout_editor_window::LayoutEditorWindow;
pub use main_window::MainWindow;
pub use message_dialog_window::MessageDialogWindow;
pub use settings_window::SettingsWindow;
pub use splits_editor_window::SplitsEditorWindow;
pub use text_prompt_dialog_window::TextPromptDialogWindow;

pub const MAIN_WINDOW_KEY: WindowKey = WindowKey::new(1);
pub const SPLITS_EDITOR_WINDOW_KEY: WindowKey = WindowKey::new(2);
pub const LAYOUT_EDITOR_WINDOW_KEY: WindowKey = WindowKey::new(3);
pub const SETTINGS_WINDOW_KEY: WindowKey = WindowKey::new(4);
pub const ABOUT_WINDOW_KEY: WindowKey = WindowKey::new(5);
pub const FIRST_DIALOG_WINDOW_KEY_RAW: u64 = 10_000;

#[derive(Clone, PartialEq, Eq)]
pub enum MainWindowAction {
    NewSplits,
    OpenSplits,
    SaveSplits,
    NewLayout,
    OpenLayout,
    SaveLayout,
    PreviousComparison,
    NextComparison,
    SetComparison(String),
    ToggleTimingMethod,
    SetTimingMethod(TimingMethod),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MainWindowWorkflow {
    Reset,
    NewSplits,
    OpenSplits,
    NewLayout,
    OpenLayout,
    Exit,
}

#[derive(Clone, Copy, Default)]
pub struct MainWindowDialogState {
    pub current_attempt_has_new_best_times: bool,
    pub splits_modified: bool,
    pub layout_modified: bool,
}

#[derive(Clone)]
pub struct MainWindowWorkflowState {
    pub workflow: MainWindowWorkflow,
    pub update_times: Option<bool>,
    pub reset_performed: bool,
    pub reset_completion: Option<ResetRequestCompletion>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MessageDialogKind {
    Info,
    Error,
    Question,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SumOfBestCleaningDecision {
    Apply,
    Skip,
    Cancel,
}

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DialogButtonLabel {
    Ok,
    Yes,
    No,
    Cancel,
}

impl DialogButtonLabel {
    pub fn resolve(self) -> &'static str {
        match self {
            Self::Ok => crate::localization::resolve_current(crate::localization::Label::Ok),
            Self::Yes => crate::localization::resolve_current(crate::localization::Label::Yes),
            Self::No => crate::localization::resolve_current(crate::localization::Label::No),
            Self::Cancel => {
                crate::localization::resolve_current(crate::localization::Label::Cancel)
            }
        }
    }
}

#[derive(Clone)]
pub struct DialogButtonConfig {
    pub label: DialogButtonLabel,
    pub command: Option<Box<AppCommand>>,
}

impl DialogButtonConfig {
    pub fn new(label: DialogButtonLabel, command: Option<AppCommand>) -> Self {
        Self {
            label,
            command: command.map(Box::new),
        }
    }
}

#[derive(Clone)]
pub struct QuestionDialogConfig {
    pub title: String,
    pub description: String,
    pub buttons: Vec<DialogButtonConfig>,
    pub default_button: usize,
    pub cancel_button: Option<usize>,
}

#[derive(Clone)]
pub enum TextPromptSubmit {
    Add,
    AddVariable,
    Import { run: Box<Run> },
    GenerateGoal,
    Copy,
    RenameComparison { old_name: String },
}

#[derive(Clone)]
pub struct TextPromptDialogConfig {
    pub title: String,
    pub description: String,
    pub label: String,
    pub placeholder: String,
    pub default_value: String,
    pub confirm_label: String,
    pub submit: TextPromptSubmit,
}

// FIXME: `AppCommand` is both the application router and the command vocabulary
// for concrete windows/workflows. It is intentionally generic enough for
// `WindowWidget`, but the result is that dialog control flow, main-window file
// workflows, settings previews, and splits-editor cleanup actions all share one
// enum. Consider making `WindowWidget` generic over its command type, or route
// through typed per-window command enums that the app shell translates at the
// ownership boundary.
#[derive(Clone)]
pub enum AppCommand {
    OpenWindow(WindowKey),
    CloseWindow(WindowKey),
    DialogButtonPressed {
        dialog: WindowKey,
        next: Option<Box<AppCommand>>,
    },
    BeginMainWindowWorkflow(MainWindowWorkflow),
    CancelMainWindowWorkflow(MainWindowWorkflowState),
    ConfirmMainWindowReset(MainWindowWorkflowState),
    ConfirmMainWindowSaveSplits {
        state: MainWindowWorkflowState,
        save: bool,
    },
    ConfirmMainWindowSaveLayout {
        state: MainWindowWorkflowState,
        save: bool,
    },
    OpenMessageDialog {
        owner: WindowKey,
        title: String,
        description: String,
        kind: MessageDialogKind,
    },
    OpenTextPromptDialog {
        owner: WindowKey,
        config: TextPromptDialogConfig,
    },
    BeginSumOfBestCleaning,
    RespondSumOfBestCleaning(SumOfBestCleaningDecision),
    SubmitTextPrompt {
        dialog: WindowKey,
        submit: TextPromptSubmit,
        text: String,
    },
    CloseLayoutEditor {
        apply: bool,
    },
    CloseSplitsEditor {
        run: Option<Box<Run>>,
        auto_splitter_path: Option<PathBuf>,
    },
    ApplySplitsEditorAutoSplitterSelection {
        auto_splitter_path: Option<PathBuf>,
    },
    PreviewUiPreferences {
        lang: Option<Lang>,
        theme: ThemePreference,
    },
    ApplySettings {
        hotkeys: HotkeyConfig,
        lang: Option<Lang>,
        theme: ThemePreference,
        always_on_top: bool,
        save_on_reset: bool,
        hardware_acceleration: bool,
        the_run: crate::the_run::TheRunSettings,
    },
}

pub trait WindowWidget {
    fn definition(&self) -> WindowDefinition;

    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<AppCommand>;

    fn popup_state_changed(&mut self) -> WidgetUpdate<AppCommand> {
        WidgetUpdate::none()
    }

    fn frame_request(&self) -> FrameRequest {
        FrameRequest::default()
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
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
        _font_manager: &FontMgr,
        _width: f32,
        _height: f32,
    ) -> GuiResult<AccessibilityTreeState>;

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<AppCommand>;
}

#[cfg(not(target_os = "windows"))]
fn main_window_icon_rgba() -> Option<&'static (Vec<u8>, u32, u32)> {
    app_icon::decoded_rgba()
}

#[cfg(target_os = "windows")]
fn main_window_icon() -> Option<&'static Icon> {
    // This module uses OnceLock only for the Windows resource-icon cache.
    // Keep its import here so other targets do not get an unused import.
    use std::sync::OnceLock;

    static WINDOW_ICON: OnceLock<Option<Icon>> = OnceLock::new();

    WINDOW_ICON
        .get_or_init(|| WinIcon::from_resource(1, None).ok().map(Into::into))
        .as_ref()
}

#[cfg(not(target_os = "windows"))]
fn main_window_icon() -> Option<Icon> {
    let (rgba, width, height) = main_window_icon_rgba()?;
    RgbaIcon::new(rgba.clone(), *width, *height)
        .ok()
        .map(Into::into)
}

pub fn with_main_window_icon(attributes: WindowAttributes) -> WindowAttributes {
    #[cfg(target_os = "windows")]
    let Some(icon) = main_window_icon().cloned() else {
        return attributes;
    };

    #[cfg(not(target_os = "windows"))]
    let Some(icon) = main_window_icon() else {
        return attributes;
    };

    attributes.with_window_icon(Some(icon))
}

pub fn current_window_theme() -> Option<Theme> {
    current_theme_preference().to_window_theme()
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
