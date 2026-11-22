//! The channel fields' side of native text editing: the native view
//! interprets presses, keys, input methods and its own context menu.

use crate::{
    ClickSettings,
    graphics::Point,
    interaction::events::{ElementState, Ime, KeyEvent, MouseButton},
    popup::content::color_picker::inputs::ColorPickerInputs,
    text::editor::{EditCommand, KillBuffer},
};

impl ColorPickerInputs {
    /// The native view tracks its own drags.
    pub(crate) fn handle_cursor_moved(&mut self, position: Point) -> bool {
        self.controller.set_pointer_position(position);
        false
    }

    /// A press only focuses: the native view interprets it right after,
    /// including secondary presses for its own context menu.
    pub(crate) fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        _click_settings: ClickSettings,
    ) -> bool {
        self.controller
            .focus_with_pointer(self.fields.fields_mut(), &self.layouts, state, button)
    }

    pub(crate) fn handle_keyboard_input(&mut self, _event: &KeyEvent) -> bool {
        false
    }

    /// A command the native view handed back: only focus traversal is left.
    pub(crate) fn handle_edit_command(
        &mut self,
        command: EditCommand,
        _kill_buffer: &KillBuffer,
    ) -> bool {
        self.controller
            .apply_widget_command(self.fields.fields_mut(), command)
    }

    /// The native view consumes the keys of its own composition, Escape
    /// included, so none reaches the popup while one is active.
    pub(crate) fn has_active_preedit(&self) -> bool {
        false
    }

    pub(crate) fn handle_ime(&mut self, _event: Ime) -> bool {
        false
    }
}
