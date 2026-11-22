//! Captured disclosure and text-field styles shared by both auto-splitter settings forms.
//! Callers resolve the appearance when rebuilding controls so editing state can survive a refresh.

use livesplit_gui::{
    graphics::Color,
    text_input::TextInputStyle,
    theme::{Appearance, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN},
    widgets::{CollapsibleSectionStyle, IconStyle, Insets},
};

pub fn auto_splitter_setting_section_style(appearance: Appearance) -> CollapsibleSectionStyle {
    let mut button = appearance.button_style();
    // Section headers are structural labels inside an already-framed editor
    // panel, so they should behave like disclosure rows rather than like
    // standalone call-to-action buttons. Keeping the hover / focus behavior but
    // stripping the raised chrome makes the hierarchy reusable without looking
    // like a stack of nested command buttons.
    button.min_width = 0.0;
    button.min_height = 0.0;
    button.padding_x = 0.0;
    button.padding_y = 0.0;
    button.border_width = 0.0;
    button.colors.fill_top = Color::TRANSPARENT;
    button.colors.fill_bottom = Color::TRANSPARENT;
    button.colors.hover_fill_top = appearance.light_row_color();
    button.colors.hover_fill_bottom = appearance.light_row_color();
    button.colors.pressed_fill_top = appearance.hover_row_color();
    button.colors.pressed_fill_bottom = appearance.hover_row_color();
    button.colors.disabled_fill_top = Color::TRANSPARENT;
    button.colors.disabled_fill_bottom = Color::TRANSPARENT;
    button.colors.border = Color::TRANSPARENT;

    CollapsibleSectionStyle {
        button_style: button,
        icon_style: IconStyle {
            size: 16.0,
            color: appearance.text_color(),
            stroke_width: 2.5,
            absolute_stroke_width: true,
            ..IconStyle::default()
        },
        header_spacing: 8.0,
        content_padding: Insets {
            top: 8.0,
            bottom: 4.0,
            ..Insets::default()
        },
    }
}

pub fn auto_splitter_path_input_style(appearance: Appearance) -> TextInputStyle {
    let mut style = appearance.text_input_style(FONT_SIZE_CONTROL);
    // These file/path fields already sit in an explicit row with their own
    // surrounding labels and an adjacent action button. Hiding the inner label
    // and using compact vertical padding keeps them aligned with the 32 px
    // "Open" button instead of inheriting the taller metadata editor chrome.
    style.label_font_size = FONT_SIZE_HIDDEN;
    style.padding_x = 10.0;
    style.padding_y = 6.0;
    style
}
