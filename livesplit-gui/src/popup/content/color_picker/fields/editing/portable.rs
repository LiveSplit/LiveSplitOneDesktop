//! The channel fields' side of this crate's own editing engine.

use crate::{
    graphics::{Point, Rect},
    interaction::events::KeyEvent,
    popup::content::color_picker::fields::ColorPickerInputs,
    text::editor::{
        EditCommand, KillBuffer, TextInputContextMenuAction, TextInputContextMenuState,
    },
};

impl ColorPickerInputs {
    pub(crate) fn apply_context_menu_action(&mut self, action: TextInputContextMenuAction) -> bool {
        self.controller
            .apply_context_menu_action(self.fields.fields_mut(), action)
    }

    pub(crate) fn prepare_context_menu(
        &mut self,
        position: Point,
    ) -> Option<TextInputContextMenuState> {
        self.controller
            .prepare_context_menu(self.fields.fields_mut(), &self.layouts, position)
    }

    pub(crate) fn context_menu_requested(&self, event: &KeyEvent) -> bool {
        self.controller.context_menu_requested(event)
    }

    pub(crate) fn focused_context_menu(
        &mut self,
        bounds: Rect,
    ) -> Option<(TextInputContextMenuState, Point)> {
        self.controller
            .keyboard_context_menu(self.fields.fields(), &self.layouts, bounds)
    }

    pub(crate) fn handle_edit_command(
        &mut self,
        command: EditCommand,
        kill_buffer: &KillBuffer,
    ) -> bool {
        self.controller.set_kill_buffer(kill_buffer.clone());
        self.controller
            .apply_edit_command(self.fields.fields_mut(), &self.layouts, command)
    }

    /// An IME composition gets the first Escape before popup dismissal. Ordinary
    /// field focus alone must not consume an extra dismissal keypress.
    pub(crate) fn has_active_preedit(&self) -> bool {
        self.controller
            .focused_field()
            .and_then(|index| self.fields.fields().get(index))
            .is_some_and(|field| field.input.has_active_preedit())
    }
}
