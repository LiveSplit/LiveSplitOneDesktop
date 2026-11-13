//! Splits-editor visual configuration shared by its feature controls.
//!
//! These factories select colors and metrics, not editing or workflow state.
//! Callers supply resolved appearance at each control's existing construction
//! boundary. These factories neither resolve preferences nor own editing state.

use crate::windows::splits_editor_window::layout::SPLITS_EDITOR_SIDE_BUTTON_WIDTH;
use livesplit_gui::{
    graphics::{Color, Point},
    text_input::{NumberSpacing, TextInputSingleLineAlign, TextInputStyle},
    theme::{Appearance, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN, FONT_SIZE_TEXT_BOX},
    widgets::{
        ButtonStyle, CardStyle, CollapsibleSectionStyle, IconStyle, Insets, PanelStyle, TableStyle,
        TextBlockAlign, TextBlockStyle,
    },
};

pub const SPLITS_EDITOR_TAB_VERTICAL_PADDING: f32 = 12.0;

/// Capture the shell's palette without changing the metadata/body layout metrics.
/// Inner feature content chooses its own reconstruction and style observations.
pub fn splits_editor_body_style(appearance: Appearance) -> CardStyle {
    CardStyle {
        fill: appearance.panel_background_color(),
        border: Color::TRANSPARENT,
        shadow: Color::TRANSPARENT,
        border_radius: 0.0,
        border_width: 0.0,
        padding: Insets {
            left: 20.0,
            right: 20.0,
            top: 20.0,
            bottom: 0.0,
        },
        shadow_offset: Point::new(0.0, 0.0),
    }
}

pub fn variables_table_style(appearance: Appearance) -> TableStyle {
    TableStyle {
        min_row_height: 36.0,
        right_column_width: 360.0,
        ..appearance.table_style()
    }
}

pub fn auto_splitter_tab_panel_style(appearance: Appearance) -> CardStyle {
    let mut style = appearance.card_style();
    style.fill = appearance.dark_row_color();
    style.border = appearance.border_color();
    style.shadow = Color::TRANSPARENT;
    style.border_radius = 0.0;
    style.border_width = 1.0;

    // The tab-local scroller now reserves and centers the scrollbar in its own
    // lane. Keeping an additional fixed right padding on the outer card makes
    // the scrollbar look offset toward the content because the whole lane then
    // has extra dead space on the border side. We therefore keep the usual
    // horizontal breathing room on the left, but let the vertical breathing
    // room live inside the scroller so content clips against the actual border
    // instead of against an outer padding band.
    style.padding = Insets {
        left: 12.0,
        top: 0.0,
        bottom: 0.0,
        right: 0.0,
    };

    style.shadow_offset = Point::new(0.0, 0.0);
    style
}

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

pub fn splits_editor_tab_scroll_style(appearance: Appearance) -> PanelStyle {
    let mut style = appearance.panel_style();
    // Match the surrounding editor body so adding scrollability does not create
    // a second nested "panel" look. This wrapper should only contribute
    // viewport clipping and scrollbar behavior. The actual visual panel is the
    // child content itself (for example the Auto Splitter card), so adding
    // wrapper padding here creates a double-inset effect that makes the tab
    // look like it has mysterious empty space above and to the right.
    style.background = appearance.panel_background_color();
    style.fill = appearance.panel_background_color();
    style.shadow = Color::TRANSPARENT;
    style.viewport_padding = 0.0;

    // Keep the top / bottom breathing room as part of the scrollable content
    // itself. That way tall content can scroll all the way to the panel border
    // like the segment table does, rather than getting clipped against outer
    // card padding before it reaches the border.
    style.content_padding = Insets {
        top: SPLITS_EDITOR_TAB_VERTICAL_PADDING,
        bottom: SPLITS_EDITOR_TAB_VERTICAL_PADDING,
        right: 12.0,
        ..Insets::default()
    };

    style.border_radius = 0.0;
    style.shadow_offset = Point::new(0.0, 0.0);
    style.scrollbar_margin = 6.0;
    // The generic scroll viewport already centers the track inside the full
    // right-side inset, which includes the normal content padding. Adding an
    // extra gutter on top of that makes the scrollbar feel a little too far
    // away from the content in this editor, so we keep the margin for the
    // track's vertical insets but let the centered lane be driven by the
    // regular right padding alone.
    style.scrollbar_gutter = 0.0;
    style
}

pub fn splits_editor_action_scroll_style(appearance: Appearance) -> PanelStyle {
    let mut style = splits_editor_tab_scroll_style(appearance);
    // The column owns its top alignment padding. Its viewport paints overflow
    // chrome in the row's gap, so neither padding nor a scrollbar lane belongs
    // inside the fixed button width.
    style.content_padding = Insets::default();
    style
}

pub fn metadata_input_row_table_style() -> TableStyle {
    TableStyle {
        odd_fill: Color::TRANSPARENT,
        even_fill: Color::TRANSPARENT,
        border: Color::TRANSPARENT,
        border_width: 0.0,
        left_cell_padding: Insets {
            right: 6.0,
            ..Insets::default()
        },
        right_cell_padding: Insets {
            left: 6.0,
            ..Insets::default()
        },
        min_row_height: 0.0,
        right_column_width: 170.0,
    }
}

pub fn splits_editor_side_button_style(appearance: Appearance) -> ButtonStyle {
    let mut style = appearance.button_style();
    style.font_size = FONT_SIZE_CONTROL;
    style.min_width = SPLITS_EDITOR_SIDE_BUTTON_WIDTH;
    style.min_height = 30.0;
    style
}

pub fn segment_cell_input_style(align_end: bool, appearance: Appearance) -> TextInputStyle {
    let mut style = appearance.text_input_style(FONT_SIZE_CONTROL);
    style.label_font_size = FONT_SIZE_HIDDEN;
    style.padding_x = 8.0;
    style.padding_y = 4.0;
    style.border_radius = 0.0;
    style.border_width = 0.0;
    style.focused_border_width = 0.0;
    style.colors.fill = Color::TRANSPARENT;
    style.colors.border = Color::TRANSPARENT;
    style.colors.focused_border = Color::TRANSPARENT;
    // Segment cells use the shared invalid text color, but they intentionally
    // don't expose a border at all. Keep the invalid border transparent so the
    // validation state only changes the text color while editing.
    style.colors.invalid_border = Color::TRANSPARENT;
    style.single_line_text_align = if align_end {
        TextInputSingleLineAlign::End
    } else {
        TextInputSingleLineAlign::Start
    };
    // End-aligned cells hold times. Equally wide digits line them up down
    // their column and keep them from shifting while they are edited.
    style.number_spacing = if align_end {
        NumberSpacing::Tabular
    } else {
        NumberSpacing::Proportional
    };
    style
}

pub fn metadata_text_input_style(align_end: bool, appearance: Appearance) -> TextInputStyle {
    let mut style = appearance.text_input_style(FONT_SIZE_TEXT_BOX);
    style.single_line_text_align = if align_end {
        TextInputSingleLineAlign::End
    } else {
        TextInputSingleLineAlign::Start
    };
    // End-aligned fields hold the start time and the attempt count, whose
    // digits should not shift the right-aligned value while it is edited.
    style.number_spacing = if align_end {
        NumberSpacing::Tabular
    } else {
        NumberSpacing::Proportional
    };
    style
}

pub fn variable_value_input_style(appearance: Appearance) -> TextInputStyle {
    let mut style = appearance.text_input_style(FONT_SIZE_CONTROL);
    style.label_font_size = FONT_SIZE_HIDDEN;
    style.padding_x = 10.0;
    style.padding_y = 4.0;
    style.single_line_text_align = TextInputSingleLineAlign::Start;
    style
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
    style.single_line_text_align = TextInputSingleLineAlign::Start;
    style
}

pub fn metadata_icon_card_style(appearance: Appearance) -> CardStyle {
    let mut style = appearance.card_style();
    style.padding = Insets::all(12.0);
    style
}

pub fn no_game_icon_text_style(appearance: Appearance) -> TextBlockStyle {
    TextBlockStyle {
        wrap: true,
        align: TextBlockAlign::Center,
        ..appearance.muted_text_style()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_aligned_cells_and_fields_line_their_digits_up() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            // Times and attempt counts: equally wide digits.
            assert_eq!(
                segment_cell_input_style(true, appearance).number_spacing,
                NumberSpacing::Tabular
            );
            assert_eq!(
                metadata_text_input_style(true, appearance).number_spacing,
                NumberSpacing::Tabular
            );

            // Names keep the font's own digit widths.
            assert_eq!(
                segment_cell_input_style(false, appearance).number_spacing,
                NumberSpacing::Proportional
            );
            assert_eq!(
                metadata_text_input_style(false, appearance).number_spacing,
                NumberSpacing::Proportional
            );
        }
    }
}
