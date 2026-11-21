//! Adapts typed window results to application-owned effects.
//!
//! Content owns presentation and local event handling; lifecycle/workflow policy
//! stays with the application. This borrowed adapter erases only the command type,
//! without wrapping content storage or adding allocation on message-free events.
//! The caller must release this borrow before applying a returned command, which
//! may remove the content or replace another window.

use crate::{
    window_commands::{
        AboutWindowCommand, AutoSplitterWindowCommand, LayoutEditorWindowCommand,
        MainWindowCommand, MessageDialogCommand, SettingsWindowCommand, SplitsEditorWindowCommand,
        TextPromptCommand,
    },
    windows::{WindowContent, WindowWidget},
};
use livesplit_gui::{
    accesskit::ActionRequest,
    diagnostics,
    dpi::LogicalSize,
    graphics::{Canvas, WindowFrame},
    input::CursorIcon,
    widgets::{Event, LabelHit, RenderState, Update},
};

#[cfg(test)]
mod tests;

/// Application-only routing envelope. Window content exposes its own result type;
/// this closed sum exists solely to finish the content borrow before effects run.
pub enum WindowCommand {
    Main(MainWindowCommand),
    SplitsEditor(SplitsEditorWindowCommand),
    AutoSplitter(AutoSplitterWindowCommand),
    Settings(SettingsWindowCommand),
    LayoutEditor(LayoutEditorWindowCommand),
    About(AboutWindowCommand),
    MessageDialog(MessageDialogCommand),
    TextPrompt(TextPromptCommand),
}

/// Object-safe routing at the application boundary, independent of native windows.
pub trait RoutedWindow: WindowContent {
    fn dispatch_event(&mut self, event: Event<'_>) -> Update<WindowCommand>;

    fn dispatch_popup_result(
        &mut self,
        result: &livesplit_gui::PopupResult,
    ) -> Update<WindowCommand>;

    fn dispatch_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<WindowCommand>;
}

impl<W: WindowWidget + WindowContent> RoutedWindow for W
where
    W::Command: Into<WindowCommand>,
{
    fn dispatch_event(&mut self, event: Event<'_>) -> Update<WindowCommand> {
        self.handle_event(event).map_message(Into::into)
    }

    fn dispatch_popup_result(
        &mut self,
        result: &livesplit_gui::PopupResult,
    ) -> Update<WindowCommand> {
        self.popup_result(result).map_message(Into::into)
    }

    fn dispatch_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<WindowCommand> {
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
        canvas: &Canvas,
        fonts: &livesplit_gui::FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> livesplit_gui::GuiResult<Option<LogicalSize<f64>>> {
        self.window.render(canvas, fonts, width, height, state)
    }

    fn render_frame(
        &mut self,
        frame: WindowFrame<'_>,
        fonts: &livesplit_gui::FontContext,
        width: f32,
        height: f32,
        state: RenderState,
    ) -> livesplit_gui::GuiResult<Option<LogicalSize<f64>>> {
        self.window.render_frame(frame, fonts, width, height, state)
    }

    fn ime_allowed(&self) -> bool {
        self.window.ime_allowed()
    }

    fn ime_cursor_area(&self) -> Option<livesplit_gui::ImeCursorArea> {
        self.window.ime_cursor_area()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.window.cursor_icon()
    }

    fn resized(&mut self, size: LogicalSize<f64>, scale_factor: f64) -> bool {
        let changed = self.window.resized(size, scale_factor);
        *self.redraw |= changed;
        changed
    }

    fn scale_factor_changed(&mut self, size: LogicalSize<f64>, scale_factor: f64) -> bool {
        let changed = self.window.scale_factor_changed(size, scale_factor);
        *self.redraw |= changed;
        changed
    }

    fn theme_changed(&mut self) {
        self.window.theme_changed()
    }

    fn present_native_switches(&mut self, switches: livesplit_gui::NativeSwitches<'_>) {
        self.window.present_native_switches(switches);
    }

    fn inspect_label(&mut self, hit: LabelHit<'_>) {
        self.window.inspect_label(hit);
    }

    fn present_native_text(&mut self, bodies: livesplit_gui::NativeTextBodies<'_>) {
        self.window.present_native_text(bodies);
    }
}

impl livesplit_gui::WindowContent for RoutedContent<'_> {
    type Command = WindowCommand;

    fn handle_event(&mut self, event: Event<'_>) -> Update<Self::Command> {
        self.window.dispatch_event(event)
    }

    fn popup_result(&mut self, result: &livesplit_gui::PopupResult) -> Update<Self::Command> {
        self.window.dispatch_popup_result(result)
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Self::Command> {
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
            .inspect_err(|error| {
                diagnostics::report(format_args!(
                    "Cannot publish window accessibility tree: {error}"
                ));
            })
            .ok()
    }
}

impl From<MainWindowCommand> for WindowCommand {
    fn from(command: MainWindowCommand) -> Self {
        Self::Main(command)
    }
}

impl From<AutoSplitterWindowCommand> for WindowCommand {
    fn from(command: AutoSplitterWindowCommand) -> Self {
        Self::AutoSplitter(command)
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
