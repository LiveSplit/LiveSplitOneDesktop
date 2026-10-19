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
    MainWindowWorkflow, MessageDialogKind, QuestionDialogConfig, SumOfBestCleaningDecision,
    TextPromptDialogConfig, TextPromptSubmit,
};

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
