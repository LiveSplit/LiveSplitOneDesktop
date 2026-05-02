use std::{sync::OnceLock, time::Instant};

#[cfg(not(target_os = "windows"))]
use image::ImageFormat;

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
        dpi::LogicalSize,
        window::{CursorIcon, Icon, Theme, WindowAttributes},
    },
};

use livesplit_core::{HotkeyConfig, Lang, Run, TimingMethod};

#[cfg(target_os = "windows")]
use livesplit_gui::winit::platform::windows::IconExtWindows;

use crate::{
    appearance::{ThemePreference, current_theme_preference},
    hotkey::HotkeyDisplayResolver,
};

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
pub const FIRST_DIALOG_WINDOW_KEY_RAW: u64 = 10_000;

#[derive(Clone, PartialEq, Eq)]
pub enum MainWindowAction {
    Reset { update_times: bool },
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MainWindowWorkflowState {
    pub workflow: MainWindowWorkflow,
    pub update_times: bool,
    pub reset_performed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MessageDialogKind {
    Error,
    Question,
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

#[derive(Clone)]
pub enum AppCommand {
    OpenWindow(WindowKey),
    CloseWindow(WindowKey),
    DialogButtonPressed {
        dialog: WindowKey,
        next: Option<Box<AppCommand>>,
    },
    BeginMainWindowWorkflow(MainWindowWorkflow),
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
    },
    PreviewAppearance(ThemePreference),
    ApplySettings {
        hotkeys: HotkeyConfig,
        lang: Option<Lang>,
        theme: ThemePreference,
        always_on_top: bool,
    },
}

pub trait WindowWidget {
    // FIXME: This trait mixes framework-level window behavior with app-specific
    // capabilities such as hotkey application, run replacement, and comparison
    // editing. The many default no-op methods hide missing implementations and
    // force the app to dispatch by WindowKey at runtime.
    fn definition(&self) -> WindowDefinition;

    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<AppCommand>;

    fn next_frame_at(&self) -> Option<Instant> {
        None
    }

    fn render(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        width: f32,
        height: f32,
        caret_visible: bool,
    ) -> GuiResult<Option<LogicalSize<f64>>>;

    fn ime_allowed(&self) -> bool {
        false
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        None
    }

    fn cursor_icon(&self) -> CursorIcon {
        CursorIcon::Default
    }

    fn apply_hotkey_config(&mut self, _config: HotkeyConfig) -> Result<(), String> {
        Ok(())
    }

    fn hotkey_display_resolver(&self) -> Option<HotkeyDisplayResolver> {
        None
    }

    fn current_run(&self) -> Option<Run> {
        None
    }

    fn main_window_dialog_state(&self) -> Option<MainWindowDialogState> {
        None
    }

    fn perform_main_window_action(&mut self, _action: MainWindowAction) -> bool {
        false
    }

    fn replace_run(&mut self, _run: Run) -> Result<(), String> {
        Ok(())
    }

    fn rename_comparison(&mut self, _old_name: String, _new_name: String) -> Result<(), String> {
        Ok(())
    }

    fn add_comparison(&mut self, _name: String) -> Result<(), String> {
        Ok(())
    }

    fn import_comparison(&mut self, _run: Run, _name: String) -> Result<(), String> {
        Ok(())
    }

    fn generate_goal_comparison(&mut self, _time: String) -> Result<(), String> {
        Ok(())
    }

    fn copy_comparison(&mut self, _name: String) -> Result<(), String> {
        Ok(())
    }

    fn owner_window_key(&self) -> Option<WindowKey> {
        None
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
    static WINDOW_ICON: OnceLock<Option<(Vec<u8>, u32, u32)>> = OnceLock::new();

    WINDOW_ICON
        .get_or_init(|| {
            let image = image::load_from_memory_with_format(
                include_bytes!(concat!(env!("OUT_DIR"), "/app-icon.png")),
                ImageFormat::Png,
            )
            .ok()?;
            let rgba = image.into_rgba8();
            let (width, height) = rgba.dimensions();
            Some((rgba.into_raw(), width, height))
        })
        .as_ref()
}

#[cfg(target_os = "windows")]
fn main_window_icon() -> Option<&'static Icon> {
    static WINDOW_ICON: OnceLock<Option<Icon>> = OnceLock::new();

    WINDOW_ICON
        .get_or_init(|| Icon::from_resource(1, None).ok())
        .as_ref()
}

#[cfg(not(target_os = "windows"))]
fn main_window_icon() -> Option<Icon> {
    let (rgba, width, height) = main_window_icon_rgba()?;
    Icon::from_rgba(rgba.clone(), *width, *height).ok()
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
