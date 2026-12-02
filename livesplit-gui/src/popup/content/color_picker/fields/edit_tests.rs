//! Windowless session-buffer integration for retained color fields.
//!
//! Fixtures inject a clipboard-free controller. They exercise the popup's actual
//! edit path without a native clipboard, window, focus event or color publication.

use crate::{
    appearance::theme::{Appearance, FONT_SIZE_BODY},
    popup::content::color_picker::fields::color_picker_text_input_style,
};

#[test]
fn picker_fields_keep_the_ordinary_text_field_focus_outline() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let base = appearance.text_input_style(FONT_SIZE_BODY);
        let picker = appearance.color_picker_style();

        for invalid in [false, true] {
            let input = color_picker_text_input_style(&picker, invalid, appearance);
            assert_eq!(input.focused_border_width, base.focused_border_width);
            assert_eq!(input.border_radius, base.border_radius);
            assert_eq!(input.colors.focused_border, base.colors.focused_border);
            assert_eq!(input.invalid, invalid);
        }
    }
}

/// Kills and yanks apply through the portable engine; a native text editor
/// keeps its own kill ring.
#[cfg(not(native_text))]
mod kills {
    use crate::{
        graphics::color::editing::{ColorValue, PickedColor},
        popup::content::color_picker::fields::{
            ColorPickerInputs, bodies_for,
            model::{ColorInputFields, ColorPickerMode},
        },
        text::editor::{
            Boundary, EditCommand, KillBuffer, TextInput, controller_without_clipboard,
        },
    };

    fn inputs() -> ColorPickerInputs {
        let fields = ColorInputFields::new(
            ColorPickerMode::Hex,
            PickedColor::new(ColorValue::new(0.2, 0.4, 0.6, 1.0)),
        );
        ColorPickerInputs {
            controller: controller_without_clipboard(),
            bodies: bodies_for(&fields),
            fields,
            layouts: Vec::new(),
            #[cfg(win32_backend)]
            painted_revisions: Vec::new(),
            #[cfg(win32_backend)]
            viewport: None,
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
}
