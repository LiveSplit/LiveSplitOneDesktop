//! Publication of one focused field's native editing area and committed value.
//!
//! The field's body itself (presentation state, publication and value
//! projection) is the shared [`NativeBody`]; this module only supplies the
//! widget's keyboard routing and focus checks. The window admits the editor
//! only after the root IME lease has stopped. AppKit never borrows a widget or
//! calls the model from its responder stack.
//!
//! [`NativeBody`]: crate::text::editor::body::NativeBody

use crate::{
    text::editor::{
        TextInputLayout, TextInputStyle, body,
        native::{Edit, Frame, Keys},
    },
    widgets::controls::text_input::{TextInput, TextInputChrome},
};
use std::slice;

impl<T: TextInputChrome> TextInput<T> {
    pub(crate) fn publish_native_area(
        &mut self,
        layout: &TextInputLayout,
        style: &TextInputStyle,
        inline: bool,
        choices: bool,
    ) {
        let field = self.model.0.field.borrow();
        self.native.publish(
            &field.input,
            layout,
            style,
            self.rect,
            Keys {
                inline,
                choices,
                list_open: self.suggestion_popup.requested(),
                grid: field.data.vertical_navigation(),
            },
        );
    }

    pub(crate) fn collect_native_text(&self, frame: &Frame) {
        let field = self.model.0.field.borrow();
        self.native
            .collect(&field.input, self.suggestion_popup.requested(), frame);
    }

    pub(crate) fn project_native_value(&mut self, edit: &Edit) -> bool {
        let mut field = self.model.0.field.borrow_mut();
        if !self
            .controller
            .editing(slice::from_ref(&*field))
            .is_some_and(|current| current.target.matches(&edit.target))
        {
            return false;
        }

        edit.value
            .as_ref()
            .is_some_and(|value| body::project_value(&mut field.input, value))
    }
}
