//! Application windows and their shared construction, event and workflow contracts.
//!
//! Concrete widget implementations live in child modules; the GUI runtime owns
//! native windows and popup lifetimes. Callers use unique window keys and maintain
//! acyclic owner links while routing these contracts on the UI thread.

// Declared first: its macros are textually scoped to the modules after it.
#[macro_use]
mod rooted;

pub mod dialogs;
pub mod editors;
pub mod main;
pub mod running_auto_splitter;
pub mod settings;

pub mod about;

use livesplit_gui::{
    AccessibilityTreeState, FontContext, GuiResult, WindowDefinition, WindowKey, WindowTheme,
};

pub use crate::{
    platform::window_icon::main_window_icon,
    timer::auto_splitter::draft::AcceptedAutoSplitter,
    ui::{
        commands::{
            DialogButtonConfig, DialogButtonLabel, MainWindowAction, MainWindowDialogState,
            MessageDialogKind, QuestionDialogConfig, SumOfBestCleaningDecision,
            TextPromptDialogConfig, TextPromptSubmit,
        },
        settings_table::{ImageRow, LayoutBackgroundBinding, background_image_chooser},
        windows::{
            dialogs::{message::MessageDialogWindow, text_prompt::TextPromptDialogWindow},
            editors::{
                layout::LayoutEditorWindow,
                splits::{SplitsEditorFile, SplitsEditorWindow, SplitsEditorWindowUiInputs},
            },
            main::{
                FileStep, MainWindow, MainWindowFile, MainWindowLanguageInputs, finish_file_action,
            },
            running_auto_splitter::AutoSplitterWindow,
            settings::{SettingsWindow, SettingsWindowInputs},
        },
    },
};
pub use about::AboutWindow;

pub const MAIN_WINDOW_KEY: WindowKey = WindowKey::new(1);
pub const SPLITS_EDITOR_WINDOW_KEY: WindowKey = WindowKey::new(2);
pub const LAYOUT_EDITOR_WINDOW_KEY: WindowKey = WindowKey::new(3);
pub const SETTINGS_WINDOW_KEY: WindowKey = WindowKey::new(4);
pub const ABOUT_WINDOW_KEY: WindowKey = WindowKey::new(5);
pub const AUTO_SPLITTER_WINDOW_KEY: WindowKey = WindowKey::new(6);
pub const FIRST_DIALOG_WINDOW_KEY_RAW: u64 = 10_000;

/// Application definition and fallible, windowless accessibility construction.
/// Runtime queries and local event results use the shared GUI content contracts;
/// callers publish the live theme before enumerating native definitions.
pub trait WindowContent: livesplit_gui::WindowPresentation {
    /// Describe the window using the application's live native-theme input.
    /// `None` follows the OS; undecorated content may retain its native default.
    /// Callers resupply the value on enumeration rather than caching a preview.
    fn definition(&self, theme: Option<WindowTheme>) -> WindowDefinition;

    fn accessibility_tree(
        &mut self,
        _window_title: &str,
        _fonts: &FontContext,
        _width: f32,
        _height: f32,
    ) -> GuiResult<AccessibilityTreeState>;
}

pub use livesplit_gui::WindowContent as WindowWidget;
