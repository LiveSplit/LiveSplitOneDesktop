//! Adapts typed window results to application-owned effects.
//!
//! Content owns presentation and local event handling; lifecycle/workflow policy
//! stays with the application. This borrowed adapter erases only the command type,
//! without wrapping content storage or adding allocation on message-free events.
//! The caller must release this borrow before applying a returned command, which
//! may remove the content or replace another window.

use livesplit_gui::{
    accesskit::ActionRequest,
    widgets::{WidgetEvent, WidgetUpdate},
};

use crate::{
    window_commands::{
        AboutWindowCommand, LayoutEditorWindowCommand, MainWindowCommand, MessageDialogCommand,
        SettingsWindowCommand, SplitsEditorWindowCommand, TextPromptCommand,
    },
    windows::{WindowContent, WindowWidget},
};

#[cfg(test)]
mod tests;

/// Application-only routing envelope. Window content exposes its own result type;
/// this closed sum exists solely to finish the content borrow before effects run.
pub enum WindowCommand {
    Main(MainWindowCommand),
    SplitsEditor(SplitsEditorWindowCommand),
    Settings(SettingsWindowCommand),
    LayoutEditor(LayoutEditorWindowCommand),
    About(AboutWindowCommand),
    MessageDialog(MessageDialogCommand),
    TextPrompt(TextPromptCommand),
}

/// Object-safe routing at the application boundary, independent of native windows.
pub trait RoutedWindow: WindowContent {
    fn dispatch_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<WindowCommand>;
    fn dispatch_popup_result(
        &mut self,
        result: &livesplit_gui::PopupResult,
    ) -> WidgetUpdate<WindowCommand>;
    fn dispatch_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<WindowCommand>;
}

impl<W: WindowWidget + WindowContent> RoutedWindow for W
where
    W::Command: Into<WindowCommand>,
{
    fn dispatch_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<WindowCommand> {
        self.handle_event(event).map_message(Into::into)
    }

    fn dispatch_popup_result(
        &mut self,
        result: &livesplit_gui::PopupResult,
    ) -> WidgetUpdate<WindowCommand> {
        self.popup_result(result).map_message(Into::into)
    }

    fn dispatch_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<WindowCommand> {
        self.handle_accessibility_action(path, request)
            .map_message(Into::into)
    }
}

/// A stack-only view of the selected content. The application retains its
/// concrete windows; this adapter lends their uniform runtime contract without
/// boxing, cloning state or keeping an application borrow across command effects.
pub struct RoutedContent<'a> {
    pub window: &'a mut dyn RoutedWindow,
    // Resize/scale changes may affect shared layout in other application windows.
    // This explicit input preserves that wider redraw publication after the
    // callback, without making the GUI content contract depend on app layout.
    pub redraw: &'a mut bool,
}

impl livesplit_gui::WindowPresentation for RoutedContent<'_> {
    fn frame_request(&self) -> livesplit_gui::FrameRequest {
        self.window.frame_request()
    }
    fn render(
        &mut self,
        canvas: &livesplit_gui::skia_safe::Canvas,
        fonts: &livesplit_gui::FontContext,
        width: f32,
        height: f32,
        state: livesplit_gui::widgets::RenderState,
    ) -> livesplit_gui::GuiResult<Option<livesplit_gui::winit::dpi::LogicalSize<f64>>> {
        self.window.render(canvas, fonts, width, height, state)
    }
    fn ime_allowed(&self) -> bool {
        self.window.ime_allowed()
    }
    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.window.ime_cursor_area()
    }
    fn cursor_icon(&self) -> livesplit_gui::winit::cursor::CursorIcon {
        self.window.cursor_icon()
    }
    fn resized(
        &mut self,
        size: livesplit_gui::winit::dpi::LogicalSize<f64>,
        scale_factor: f64,
    ) -> bool {
        let changed = self.window.resized(size, scale_factor);
        *self.redraw |= changed;
        changed
    }
    fn scale_factor_changed(
        &mut self,
        size: livesplit_gui::winit::dpi::LogicalSize<f64>,
        scale_factor: f64,
    ) -> bool {
        let changed = self.window.scale_factor_changed(size, scale_factor);
        *self.redraw |= changed;
        changed
    }
    fn theme_changed(&mut self) {
        self.window.theme_changed()
    }
}

impl livesplit_gui::WindowContent for RoutedContent<'_> {
    type Command = WindowCommand;
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Self::Command> {
        self.window.dispatch_event(event)
    }
    fn popup_result(&mut self, result: &livesplit_gui::PopupResult) -> WidgetUpdate<Self::Command> {
        self.window.dispatch_popup_result(result)
    }
    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<Self::Command> {
        self.window.dispatch_accessibility_action(path, request)
    }
    fn accessibility_update(
        &mut self,
        title: &str,
        fonts: &livesplit_gui::FontContext,
        width: f32,
        height: f32,
    ) -> Option<livesplit_gui::AccessibilityTreeState> {
        // Preserve optional native-tree publication: a layout failure leaves the
        // previous native tree intact, while windowless callers keep its Result.
        self.window
            .accessibility_tree(title, fonts, width, height)
            .ok()
    }
}

impl From<MainWindowCommand> for WindowCommand {
    fn from(command: MainWindowCommand) -> Self {
        Self::Main(command)
    }
}

impl From<SplitsEditorWindowCommand> for WindowCommand {
    fn from(command: SplitsEditorWindowCommand) -> Self {
        Self::SplitsEditor(command)
    }
}

impl From<SettingsWindowCommand> for WindowCommand {
    fn from(command: SettingsWindowCommand) -> Self {
        Self::Settings(command)
    }
}

impl From<LayoutEditorWindowCommand> for WindowCommand {
    fn from(command: LayoutEditorWindowCommand) -> Self {
        Self::LayoutEditor(command)
    }
}

impl From<AboutWindowCommand> for WindowCommand {
    fn from(command: AboutWindowCommand) -> Self {
        Self::About(command)
    }
}

impl From<MessageDialogCommand> for WindowCommand {
    fn from(command: MessageDialogCommand) -> Self {
        Self::MessageDialog(command)
    }
}

impl From<TextPromptCommand> for WindowCommand {
    fn from(command: TextPromptCommand) -> Self {
        Self::TextPrompt(command)
    }
}
