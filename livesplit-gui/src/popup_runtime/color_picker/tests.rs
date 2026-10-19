//! Pure color-picker input styling with captured and live appearance inputs.
//!
//! No picker/controller, clipboard, font service or native window is constructed.
//! Caller-authored request colors remain snapshots; only the text-input defaults
//! identified by the helper may follow the supplied resolved appearance.

use super::*;

#[test]
fn input_styles_preserve_request_colors_and_use_only_explicit_live_defaults() {
    let mut captured = Appearance::Dark.color_picker_style();
    // Tagged request colors distinguish retained caller styling from rebuilding
    // the complete input or picker style out of the live appearance.
    const CAPTURED_FILL: Color = Color::from_rgb(17, 31, 47);
    const CAPTURED_TEXT: Color = Color::from_rgb(53, 71, 89);
    const CAPTURED_INVALID: Color = Color::from_rgb(97, 113, 131);
    captured.colors.input_fill = CAPTURED_FILL;
    captured.colors.input_text = CAPTURED_TEXT;
    captured.colors.invalid_input_text = CAPTURED_INVALID;
    for appearance in [Appearance::Dark, Appearance::Light, Appearance::Dark] {
        let live = appearance.text_input_style(crate::theme::FONT_SIZE_BODY);
        for invalid in [false, true] {
            let input = color_picker_text_input_style(&captured, invalid, appearance);
            assert_eq!(input.invalid, invalid);
            assert_eq!(input.colors.fill, CAPTURED_FILL);
            assert_eq!(input.colors.text, CAPTURED_TEXT);
            assert_eq!(input.colors.invalid_text, CAPTURED_INVALID);
            assert_eq!(input.colors.invalid_border, CAPTURED_INVALID);
            assert_eq!(
                input.colors.focused_border,
                captured.colors.input_focus_border
            );
            assert_eq!(input.colors.label, captured.colors.muted_text);
            assert_eq!(input.colors.selection, live.colors.selection);
            assert_eq!(
                input.colors.unfocused_selection,
                live.colors.unfocused_selection
            );
            assert_eq!(
                input.colors.preedit_background,
                live.colors.preedit_background
            );
        }
    }
}
