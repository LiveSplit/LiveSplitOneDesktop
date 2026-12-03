//! Decorative icons for popup action rows. The caller retains one icon per
//! row and supplies its current label color. Input and accessibility belong
//! to the row as a whole.

use crate::{
    FontContext, GuiResult,
    graphics::{Canvas, Color, Rect},
    widgets::{Icon, IconDefinition, IconStyle, Widget},
};

/// Logical pixels. The glyph sits inside the leading menu column with its
/// authored margins. An absolute stroke keeps it legible at this small size.
const SIZE: f32 = 16.0;
const STROKE_WIDTH: f32 = 2.0;
const LEFT_INSET: f32 = 13.0;

/// Compile the immutable paths once per popup so hover and theme changes
/// only update the color and placement.
pub(crate) fn new(definition: &IconDefinition) -> Icon {
    Icon::from_definition(definition)
        .expect("popup menu icon definitions are valid static vectors")
        .with_style(IconStyle {
            size: SIZE,
            stroke_width: STROKE_WIDTH,
            absolute_stroke_width: true,
            ..IconStyle::default()
        })
}

pub(crate) fn draw(
    canvas: &Canvas,
    fonts: &FontContext,
    row: Rect,
    icon: &mut Icon,
    color: Color,
) -> GuiResult<()> {
    // General menus and text-field menus have different row heights.
    let rect = Rect::from_xywh(
        row.left + LEFT_INSET,
        row.center_y() - SIZE * 0.5,
        SIZE,
        SIZE,
    );
    icon.set_color(color);
    <Icon as Widget<()>>::layout(icon, fonts, rect)?;
    <Icon as Widget<()>>::draw(icon, canvas, fonts, false)
}
