//! Windowless session-buffer integration for retained color fields.
//!
//! Fixtures inject a clipboard-free controller. They exercise the popup's actual
//! edit path without a native clipboard, window, focus event or color publication.

use crate::{
    color_model::ColorValue,
    popup_runtime::color_picker::{
        input_model::{ColorInputFields, ColorPickerMode},
        inputs::ColorPickerInputs,
    },
    text_input::{Boundary, EditCommand, KillBuffer, TextInput, controller_without_clipboard},
};

fn inputs() -> ColorPickerInputs {
    ColorPickerInputs {
        controller: controller_without_clipboard(),
        fields: ColorInputFields::new(ColorPickerMode::Hex, ColorValue::new(0.2, 0.4, 0.6, 1.0)),
        layouts: Vec::new(),
    }
}

#[test]
fn color_fields_exchange_kills_with_ordinary_text_after_the_source_closes() {
    let buffer = KillBuffer::default();
    let mut source = TextInput::new("00ff00".into(), false);
    source.select_all();
    assert!(source.kill_to(0, &buffer));
    drop(source);

    let mut picker = inputs();
    picker
        .controller
        .set_focused_field(picker.fields.fields_mut(), Some(0));
    picker.handle_edit_command(EditCommand::SelectAll, &buffer);
    assert!(picker.handle_edit_command(EditCommand::Yank, &buffer));
    assert_eq!(picker.fields.fields()[0].input.text(), "00ff00");
    picker.handle_edit_command(EditCommand::SelectAll, &buffer);
    assert!(picker.handle_edit_command(EditCommand::Kill(Boundary::ParagraphEnd), &buffer));
    assert_eq!(picker.fields.fields()[0].input.text(), "");
    drop(picker);

    let mut reopened = inputs();
    reopened
        .controller
        .set_focused_field(reopened.fields.fields_mut(), Some(0));
    reopened.handle_edit_command(EditCommand::SelectAll, &buffer);
    assert!(reopened.handle_edit_command(EditCommand::Yank, &buffer));
    assert_eq!(reopened.fields.fields()[0].input.text(), "00ff00");

    let mut destination = TextInput::new(String::new(), false);
    assert!(buffer.yank_into(&mut destination));
    assert_eq!(destination.text(), "00ff00");
    assert!(destination.undo());
    assert_eq!(destination.text(), "");
}
