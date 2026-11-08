//! The channel fields' side of this crate's own editing engine.

use crate::{
    ClickSettings,
    popup_runtime::color_picker::inputs::ColorPickerInputs,
    text_input::{EditCommand, KillBuffer, TextInputContextMenuAction, TextInputContextMenuState},
};
use skia_safe::Point;
use winit::event::{ElementState, Ime, KeyEvent, MouseButton};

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

    pub(crate) fn focused_context_menu(&mut self) -> Option<(usize, TextInputContextMenuState)> {
        let index = self.controller.focused_field()?;
        let state = self
            .controller
            .focused_context_menu_state(self.fields.fields())?;
        Some((index, state))
    }

    pub(crate) fn handle_cursor_moved(&mut self, position: Point) -> bool {
        self.controller
            .handle_cursor_moved(self.fields.fields_mut(), &self.layouts, position)
    }

    pub(crate) fn handle_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        click_settings: ClickSettings,
    ) -> bool {
        self.controller.handle_mouse_input(
            self.fields.fields_mut(),
            &self.layouts,
            state,
            button,
            click_settings,
        )
    }

    pub(crate) fn handle_keyboard_input(&mut self, event: &KeyEvent) -> bool {
        self.controller
            .handle_keyboard_input(self.fields.fields_mut(), &self.layouts, event)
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

    pub(crate) fn handle_ime(&mut self, event: Ime) -> bool {
        self.controller
            .handle_ime_event(self.fields.fields_mut(), event)
    }
}
