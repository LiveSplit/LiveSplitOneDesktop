//! Application windows and their shared construction, event and workflow contracts.
//!
//! Concrete widget implementations live in child modules; the GUI runtime owns
//! native windows and popup lifetimes. Callers use unique window keys and maintain
//! acyclic owner links while routing these contracts on the UI thread.

mod about_window;
mod catalog_error_text;
mod dialog_buttons;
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
    AccessibilityBuilder, AccessibilityTreeState, FontContext, GuiResult, PopupCommandProducer,
    RichClipboard, TextClipboard, WindowDefinition, WindowKey, WindowTheme,
    graphics::Rect,
    widgets::{RetainedTextInput, TextInput, TextInputChrome, TextInputHandle, Widget},
};

pub use crate::{
    platform::window_icon::main_window_icon,
    window_commands::{
        DialogButtonConfig, DialogButtonLabel, MainWindowAction, MainWindowDialogState,
        MainWindowWorkflow, MessageDialogKind, QuestionDialogConfig, SumOfBestCleaningDecision,
        TextPromptDialogConfig, TextPromptSubmit,
    },
};
pub use about_window::AboutWindow;
pub use layout_editor_window::LayoutEditorWindow;
pub use main_window::{
    FileStep, MainWindow, MainWindowFile, MainWindowLanguageInputs, finish_file_action,
};
pub use message_dialog_window::MessageDialogWindow;
pub use settings_table::{ImageRow, LayoutBackgroundBinding, background_image_chooser};
pub use settings_window::{
    SettingsWindow, SettingsWindowLanguageInputs, SettingsWindowThemeInputs,
};
pub use splits_editor_window::{
    AcceptedAutoSplitter, AutoSplitterWindow, SplitsEditorFile, SplitsEditorWindow,
    SplitsEditorWindowUiInputs,
};
pub use text_prompt_dialog_window::TextPromptDialogWindow;

/// Application-owned services for constructing editable fields. Windows and
/// transient popups share the clipboard so the X11 selection still has an owner
/// after the field that published it closes. The popup producer stays weak.
#[derive(Clone)]
pub struct EditorControls {
    pub popups: PopupCommandProducer,
    pub clipboard: TextClipboard,
    /// Links and selected documents share ownership of X11/Wayland clipboard
    /// offers across window closure and editor replacement.
    pub rich_clipboard: RichClipboard,
}

impl EditorControls {
    /// Create one editing session per application and share it across windows.
    pub fn new(popups: PopupCommandProducer) -> Self {
        Self {
            popups,
            clipboard: TextClipboard::default(),
            rich_clipboard: RichClipboard::default(),
        }
    }

    /// Windowless fixtures using an unmounted popup producer. Tests dispatching
    /// actual popup commands must pass a producer from their own live queue.
    #[cfg(test)]
    pub fn for_tests() -> Self {
        Self::new(livesplit_gui::PopupCommandQueue::new().producer())
    }

    /// Mount a field with this session's clipboard and context menus.
    pub fn input<T: TextInputChrome>(&self, model: TextInputHandle<T>) -> TextInput<T> {
        TextInput::with_clipboard(model, &self.popups, &self.clipboard)
    }

    /// Reuse the model's mounted view when rebuilding within this session.
    pub fn retained_input<T: TextInputChrome>(
        &self,
        model: TextInputHandle<T>,
    ) -> RetainedTextInput<T> {
        TextInput::retained_with_clipboard(model, &self.popups, &self.clipboard)
    }
}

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

/// Lay out the root before collecting nodes so their bounds and action paths
/// describe the same widget tree, including on a query before the first paint.
fn widget_accessibility_tree<M>(
    root: &mut impl Widget<M>,
    title: &str,
    fonts: &FontContext,
    width: f32,
    height: f32,
) -> GuiResult<AccessibilityTreeState> {
    let bounds = Rect::from_xywh(0.0, 0.0, width, height);
    root.layout(fonts, bounds)?;
    let mut builder = AccessibilityBuilder::new(title, bounds);
    let mut nodes = Vec::new();
    root.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    Ok(builder.finish(nodes))
}

pub use livesplit_gui::WindowContent as WindowWidget;
