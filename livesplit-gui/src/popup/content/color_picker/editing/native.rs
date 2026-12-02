//! Channel fields with native editing: their views show the platform's own
//! text menu.

use crate::{
    ClickSettings, PopupResult,
    interaction::events::{ElementState, KeyEvent, MouseButton},
    popup::{PopupCommandProducer, PopupUpdate, content::color_picker::ColorPickerPopup},
    text::editor::FieldPointer,
};

/// Native editing keeps no popup state.
pub(crate) struct State;

impl State {
    /// The popup publishes nothing through its queue: only a nested context
    /// menu would.
    pub(crate) fn new(_producer: PopupCommandProducer) -> Self {
        Self
    }
}

impl ColorPickerPopup {
    /// A secondary press only focuses the field under it, so the native
    /// menu's actions reach that field's editor.
    pub(crate) fn interpret_context_press(
        &mut self,
        state: ElementState,
        button: MouseButton,
        click_settings: ClickSettings,
    ) -> PopupUpdate {
        PopupUpdate::from(self.inputs.borrow_mut().handle_pointer(
            FieldPointer::Button {
                position: self.cursor_position,
                state,
                button,
                clicks: click_settings,
            },
            None,
        ))
    }

    /// The native view handles the menu shortcut of its own field.
    pub(crate) fn open_keyboard_context_menu(&mut self, _event: &KeyEvent) -> Option<PopupUpdate> {
        None
    }

    pub(crate) fn open_focused_context_menu(&mut self) -> Option<PopupUpdate> {
        None
    }

    /// The popup opens no menu whose result edits its fields.
    pub(crate) fn apply_editing_result(&mut self, _result: &PopupResult) -> PopupUpdate {
        PopupUpdate::none()
    }
}
