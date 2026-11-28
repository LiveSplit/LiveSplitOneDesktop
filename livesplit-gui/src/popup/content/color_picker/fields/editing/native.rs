//! The channel fields' side of native text editing: the native view
//! interprets presses, keys, input methods and its own context menu.

use crate::{
    popup::content::color_picker::fields::ColorPickerInputs,
    text::editor::{EditCommand, KillBuffer},
};

impl ColorPickerInputs {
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
}
