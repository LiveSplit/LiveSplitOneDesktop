//! The engine for platforms whose text system edits every field.
//!
//! The native view (see `platform::controls::text_editor`) owns caret placement, click
//! counting, selection tracking, keyboard and IME editing, the clipboard and
//! its own context menu. This engine therefore keeps no state: a press only
//! moves logical focus, so that the native editor attaches to the right field,
//! and the only commands the view hands back are focus traversal and those the
//! widget consumes itself (suggestions, scrolling). Edit-menu actions while
//! the native editor is attached go to it directly, so the controller offers
//! none of its own.

use crate::{
    TextClipboard, TextDragSource,
    graphics::Rect,
    interaction::events::{ElementState, Ime, KeyEvent, MouseButton},
    text::editor::{
        EditCommand, FieldPointer, TextInput, TextInputController, TextInputField, TextInputLayout,
        editing,
    },
};

/// The native engine keeps no state between events.
pub(crate) struct Engine;

impl TextInputController {
    // AppKit's native editor receives its own text drags.
    pub(crate) fn text_drop<T>(
        &mut self,
        _: &mut [TextInputField<T>],
        _: &[TextInputLayout],
        _: Option<Rect>,
        _: crate::TextDrop<'_>,
    ) -> bool {
        false
    }

    pub(crate) fn finish_text_move<T>(
        &mut self,
        _: &mut [TextInputField<T>],
        _: &std::rc::Rc<crate::TextDragOrigin>,
    ) -> bool {
        false
    }
}

impl Engine {
    pub(crate) fn new(_clipboard: TextClipboard) -> Self {
        Self
    }

    /// A native editor is the input method's client itself and shares its
    /// own text; the root view's session shares none.
    pub(crate) fn ime_surrounding(
        &self,
        _input: &crate::text::editor::TextInput,
    ) -> Option<std::rc::Rc<crate::interaction::events::ImeSurrounding>> {
        None
    }

    #[cfg(test)]
    pub(crate) fn hermetic() -> Self {
        Self
    }

    pub(crate) fn availability(&self, _input: &TextInput) -> editing::Availability {
        editing::Availability::default()
    }

    /// The native editor ends its own composition when it loses focus.
    pub(crate) fn release<T>(&mut self, _field: &mut TextInputField<T>) {}

    pub(crate) fn focus_moved(&mut self, _fields: usize) {}

    pub(crate) fn cancel_pointer(&mut self) {}

    pub(crate) fn captures_pointer(&self) -> bool {
        // AppKit tracks selection drags and their releases in the native view.
        false
    }
}

impl TextInputController {
    /// AppKit delivers committed edits through its native editor. Replaying
    /// the corresponding key or input-method event would insert text twice.
    pub fn handle_keyboard_input<T>(
        &mut self,
        _fields: &mut [TextInputField<T>],
        _layouts: &[TextInputLayout],
        _event: &KeyEvent,
    ) -> bool {
        false
    }

    pub fn handle_ime_event<T>(&mut self, _fields: &mut [TextInputField<T>], _event: Ime) -> bool {
        false
    }

    pub(crate) fn pointer_event<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        event: FieldPointer,
        _source: Option<&dyn TextDragSource>,
        _viewport: Option<Rect>,
    ) -> bool {
        match event {
            FieldPointer::Move(_) => false, // The native view tracks the drag.
            FieldPointer::Button { state, button, .. } => {
                self.focus_with_pointer(fields, layouts, state, button)
            }
        }
    }

    /// A press on the fields: it only moves focus. The native view receives
    /// the same press right after this one and places the caret, counts
    /// clicks, tracks drag selection and shows its own context menu.
    ///
    /// A primary press outside every field blurs, like any other press there.
    /// A secondary press only focuses: outside a field it belongs to whatever
    /// is under the pointer. Releases have nothing left to finish. Returns
    /// whether the focused field changed.
    pub(crate) fn focus_with_pointer<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        layouts: &[TextInputLayout],
        state: ElementState,
        button: MouseButton,
    ) -> bool {
        if state != ElementState::Pressed {
            return false;
        }

        let index = layouts
            .iter()
            .position(|layout| layout.contains(self.cursor_position));
        let focuses = match button {
            MouseButton::Left => true,
            MouseButton::Right => index.is_some(),
            _ => false,
        };
        if !focuses {
            return false;
        }

        let changed = self.focused_field != index;
        self.focus_field(fields, index);
        changed
    }

    /// A command the native editor handed back: only focus traversal is left
    /// for the controller. Returns whether to redraw.
    pub(crate) fn apply_widget_command<T>(
        &mut self,
        fields: &mut [TextInputField<T>],
        command: EditCommand,
    ) -> bool {
        self.apply_focus_command(fields, command)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        graphics::Point,
        interaction::events::{ElementState, MouseButton},
        text::editor::{
            EditCommand, TextInputField,
            controller::fixtures::{controller_without_clipboard, layout},
        },
    };
    use std::slice;

    #[test]
    fn a_press_only_moves_focus() {
        let inside = Point::new(30.0, 20.0);
        let outside = Point::new(400.0, 20.0);
        let mut controller = controller_without_clipboard();
        controller.focused_field = None;
        let mut field = TextInputField::new((), "alpha beta".into(), false);
        field.input.set_selection(2, 4);
        let layouts = [layout(&mut field.input)];

        // A secondary press outside the field belongs to what is under it.
        controller.set_pointer_position(outside);
        assert!(!controller.focus_with_pointer(
            slice::from_mut(&mut field),
            &layouts,
            ElementState::Pressed,
            MouseButton::Right,
        ));
        assert_eq!(controller.focused_field(), None);

        // Repeated presses neither place the caret nor count clicks: the native
        // view interprets them. Only the first one changes focus.
        controller.set_pointer_position(inside);
        for (button, changed) in [
            (MouseButton::Left, true),
            (MouseButton::Left, false),
            (MouseButton::Right, false),
        ] {
            assert_eq!(
                controller.focus_with_pointer(
                    slice::from_mut(&mut field),
                    &layouts,
                    ElementState::Pressed,
                    button,
                ),
                changed
            );
            assert!(!controller.focus_with_pointer(
                slice::from_mut(&mut field),
                &layouts,
                ElementState::Released,
                button,
            ));
            assert_eq!(controller.focused_field(), Some(0));
            assert_eq!(field.input.selection_range(), 2..4);
        }

        // A primary press elsewhere blurs, as any press outside the field does.
        controller.set_pointer_position(outside);
        assert!(controller.focus_with_pointer(
            slice::from_mut(&mut field),
            &layouts,
            ElementState::Pressed,
            MouseButton::Left,
        ));
        assert_eq!(controller.focused_field(), None);
    }

    #[test]
    fn handed_back_commands_only_traverse_focus() {
        let mut fields = [
            TextInputField::new((), "first".into(), false),
            TextInputField::new((), "second".into(), true),
        ];
        let mut controller = controller_without_clipboard();

        // Return in a single-line field moves on without selecting.
        assert!(controller.apply_widget_command(&mut fields, EditCommand::InsertNewline));
        assert_eq!(controller.focused_field(), Some(1));
        assert!(!fields[1].input.has_selection());

        // A multi-line field inserts its own line breaks natively.
        assert!(!controller.apply_widget_command(&mut fields, EditCommand::InsertNewline));
        assert_eq!(fields[1].input.text(), "second");

        // Tab selects the next field; Escape leaves the fields.
        assert!(
            controller
                .apply_widget_command(&mut fields, EditCommand::NextField { backwards: false })
        );
        assert_eq!(controller.focused_field(), Some(0));
        assert_eq!(fields[0].input.selection_range(), 0.."first".len());
        assert!(controller.apply_widget_command(&mut fields, EditCommand::Cancel));
        assert_eq!(controller.focused_field(), None);

        // Editing is the native view's: nothing else applies here.
        assert!(!controller.apply_widget_command(&mut fields, EditCommand::SelectAll));
    }
}
