//! Splits-editor visual configuration shared by its feature controls.
//!
//! These factories select colors and metrics, not editing or workflow state.
//! Callers supply resolved appearance at each control's existing construction
//! boundary. These factories neither resolve preferences nor own editing state.

use crate::ui::windows::splits_editor_window::layout::SPLITS_EDITOR_SIDE_BUTTON_WIDTH;
use livesplit_gui::{
    graphics::{Color, Point},
    text_input::{TextInputContent, TextInputStyle},
    theme::{Appearance, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN, FONT_SIZE_TEXT_BOX},
    widgets::{
        ButtonStyle, CardStyle, CollapsibleSectionStyle, IconStyle, Insets, PanelStyle,
        TableColumn, TableStyle, TextBlockAlign, TextBlockStyle,
    },
};

/// Logical thickness used by both axes of the segment table and the tab panels.
const PANEL_SCROLLBAR_WIDTH: f32 = 10.0;
/// Logical clearance around each scrollbar inside a framed editor panel.
const PANEL_SCROLLBAR_MARGIN: f32 = 6.0;
/// Space used by the scrollbar in the Variables cells and the other form tabs,
/// including four logical pixels of clearance on each side of its track.
pub const TAB_SCROLLBAR_INSET: f32 = PANEL_SCROLLBAR_WIDTH + 2.0 * 4.0;
/// Surrounds tab content, including an empty table's message. Populated
/// tables apply the horizontal inset inside their cells so row fills reach the frame.
pub const TAB_CONTENT_PADDING: Insets = Insets::all(TAB_SCROLLBAR_INSET);
/// Space outside the final column for the bar and the gaps to the field and border.
pub const PANEL_SCROLLBAR_LANE_WIDTH: f32 = PANEL_SCROLLBAR_WIDTH + 2.0 * PANEL_SCROLLBAR_MARGIN;

/// Track dimensions shared by scrollable Splits Editor panels. Each host
/// decides where its controls end relative to the track.
pub fn editor_panel_scroll_style(appearance: Appearance) -> PanelStyle {
    PanelStyle {
        viewport_padding: 0.0,
        shadow: Color::TRANSPARENT,
        border_radius: 0.0,
        scrollbar_width: PANEL_SCROLLBAR_WIDTH,
        scrollbar_margin: PANEL_SCROLLBAR_MARGIN,
        ..appearance.panel_style()
    }
}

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
    let base = appearance.table_style();
    TableStyle {
        // The viewport owns the frame, so the table paints only its row fills.
        border: Color::TRANSPARENT,
        border_width: 0.0,
        min_row_height: 36.0,
        constrained_column: TableColumn::Right(360.0),
        // Match the outer edges even when there is nothing to scroll. The
        // right inset also leaves room for the thumb over the row fill.
        left_cell_padding: Insets {
            left: TAB_SCROLLBAR_INSET,
            ..base.left_cell_padding
        },
        right_cell_padding: Insets {
            right: TAB_SCROLLBAR_INSET,
            ..base.right_cell_padding
        },
        ..base
    }
}

pub fn auto_splitter_tab_panel_style(appearance: Appearance) -> CardStyle {
    let mut style = appearance.card_style();
    style.fill = appearance.dark_row_color();
    style.border = appearance.border_color();
    style.shadow = Color::TRANSPARENT;
    style.border_radius = 0.0;
    style.border_width = 1.0;

    // The card paints the frame. Its scroller owns all four inner margins so
    // centering the scrollbar in one of them cannot make the others unequal.
    style.padding = Insets::all(style.border_width);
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
    let mut style = editor_panel_scroll_style(appearance);
    style.background = appearance.panel_background_color();
    style.fill = appearance.panel_background_color();

    // The same space surrounds the content at rest, whether or not it
    // overflows. Vertical margins scroll with the first and last rows.
    style.content_padding = TAB_CONTENT_PADDING;

    style.shadow_offset = Point::new(0.0, 0.0);
    style
}

/// The table owns the padding for its controls. Only the thumb needs to paint
/// over the full-width stripes; track clicks still use the shared geometry.
pub fn variables_scroll_style(appearance: Appearance) -> PanelStyle {
    PanelStyle {
        content_padding: Insets::default(),
        scrollbar_track: Color::TRANSPARENT,
        ..editor_panel_scroll_style(appearance)
    }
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
        constrained_column: TableColumn::Right(170.0),
    }
}

pub fn splits_editor_side_button_style(appearance: Appearance) -> ButtonStyle {
    let mut style = appearance.button_style();
    style.font_size = FONT_SIZE_CONTROL;
    style.min_width = SPLITS_EDITOR_SIDE_BUTTON_WIDTH;
    style.min_height = 30.0;
    style
}

/// The style of a segment table cell holding `content` (a name or a time).
pub fn segment_cell_input_style(
    content: TextInputContent,
    appearance: Appearance,
) -> TextInputStyle {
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
    style.content = content;
    style
}

/// The style of a metadata field holding `content` (the game and category
/// names, or the start time and the attempt count).
pub fn metadata_text_input_style(
    content: TextInputContent,
    appearance: Appearance,
) -> TextInputStyle {
    let mut style = appearance.text_input_style(FONT_SIZE_TEXT_BOX);
    style.content = content;
    style
}

pub fn variable_value_input_style(appearance: Appearance) -> TextInputStyle {
    let mut style = appearance.text_input_style(FONT_SIZE_CONTROL);
    style.label_font_size = FONT_SIZE_HIDDEN;
    style.padding_x = 10.0;
    style.padding_y = 4.0;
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
    use livesplit_gui::{
        text_input::{NumberSpacing, TextInputSingleLineAlign},
        widgets::compute_scrollable_panel_layout,
    };

    #[test]
    fn tab_insets_are_stable_across_the_overflow_threshold() {
        let size = (320.0, 180.0);
        for appearance in [Appearance::Dark, Appearance::Light] {
            let style = splits_editor_tab_scroll_style(appearance);
            for height in [size.1 / 2.0, size.1 * 2.0] {
                let layout = compute_scrollable_panel_layout(size, 0.0, height, &style);
                let bounds = layout.content_rect();
                assert_eq!(
                    [
                        bounds.left,
                        bounds.top,
                        size.0 - bounds.right,
                        size.1 - bounds.bottom
                    ],
                    [18.0; 4]
                );
                let center = Point::new((size.0 + bounds.right) * 0.5, size.1 * 0.5);
                assert_eq!(layout.scrollbar_track_contains(center), height > size.1);
            }
        }
    }

    #[test]
    fn numeric_cells_and_fields_sit_at_the_end_with_tabular_digits() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for style in [
                segment_cell_input_style(TextInputContent::Number, appearance),
                metadata_text_input_style(TextInputContent::Number, appearance),
            ] {
                assert_eq!(style.content.alignment(), TextInputSingleLineAlign::End);
                assert_eq!(style.content.number_spacing(), NumberSpacing::Tabular);
            }

            for style in [
                segment_cell_input_style(TextInputContent::Text, appearance),
                metadata_text_input_style(TextInputContent::Text, appearance),
            ] {
                assert_eq!(style.content.alignment(), TextInputSingleLineAlign::Start);
                assert_eq!(style.content.number_spacing(), NumberSpacing::Proportional);
            }
        }
    }
}
