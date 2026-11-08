//! Shared comparisons of captured editor input styles against their factories.
//!
//! These assertions compare data, not pixels or editing state. Callers choose the
//! expected capture and apply any live selection/validation overrides separately;
//! behavior, geometry and lifetime assertions stay in their owning fixtures.

use livesplit_gui::text_input::TextInputStyle;

/// Compare the complete style without copying the factory's palette or metrics.
#[track_caller]
pub fn assert_text_input_style(actual: &TextInputStyle, expected: &TextInputStyle) {
    let metrics = |s: &TextInputStyle| {
        [
            s.label_font_size,
            s.text_font_size,
            s.padding_x,
            s.padding_y,
            s.border_radius,
            s.border_width,
            s.focused_border_width,
            s.line_height_factor,
            s.caret_width,
            s.single_line_layout_width,
            s.single_line_scroll_padding,
            s.trailing_text_gap,
        ]
    };

    let colors = |s: &TextInputStyle| {
        let c = s.colors;
        [
            c.fill,
            c.border,
            c.focused_border,
            c.invalid_border,
            c.label,
            c.text,
            c.invalid_text,
            c.placeholder,
            c.selection,
            c.unfocused_selection,
            c.preedit_text,
            c.preedit_background,
        ]
    };

    assert_eq!(metrics(actual), metrics(expected));
    assert_eq!(colors(actual), colors(expected));
    assert_eq!(actual.colors.selected_text, expected.colors.selected_text);
    assert_eq!(actual.font_families, expected.font_families);
    assert!(actual.single_line_text_align == expected.single_line_text_align);

    assert_eq!(
        actual.reserve_trailing_text_space,
        expected.reserve_trailing_text_space
    );

    assert_eq!(actual.invalid, expected.invalid);
    // `TextInputCaret` has no `Debug`, so this compares without `assert_eq!`.
    assert!(actual.caret == expected.caret);
}
