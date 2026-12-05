//! The native view draws the text, its selection, composition and caret.

use crate::{
    graphics::{Canvas, text::TextStyle},
    text::{
        editor::{
            SelectionAppearance, TextInput, TextInputProps, TextInputStyle,
            render::{glyphs::Composition, prepare::PreparedTextInput},
        },
        paragraph::ParagraphBuilder,
    },
};

/// The field's text as one run: the paragraph only lays the text out (hit
/// geometry, the caret, the IME area); the native view draws its own
/// selection and composition.
pub(crate) fn add_runs(
    builder: &mut ParagraphBuilder,
    input: &TextInput,
    _style: &TextInputStyle,
    _props: TextInputProps<'_>,
    base_text_style: &TextStyle,
    display_text: &str,
) -> Composition {
    builder.push_style(base_text_style);
    builder.add_text(input.presentation_text(display_text).as_ref());
    builder.pop();
    Composition {
        display: None,
        cursor: None,
    }
}

pub(crate) fn draw_text(
    _canvas: &Canvas,
    _input: &TextInput,
    _style: &TextInputStyle,
    _prepared: &PreparedTextInput,
    _selection: SelectionAppearance,
) {
}

pub(crate) fn draw_caret(
    _canvas: &Canvas,
    _input: &TextInput,
    _style: &TextInputStyle,
    _prepared: &PreparedTextInput,
    _props: TextInputProps<'_>,
) {
}
