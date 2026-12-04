//! Measures wrapped tooltip text and padding before a popup is requested.
//! Callers supply the style and fonts; native placement uses the target rectangle.

use crate::{
    FontContext,
    graphics::text::FontStyle,
    widgets::{TooltipStyle, content::typography::measure_text},
};

pub(crate) fn measure(fonts: &FontContext, text: &str, style: &TooltipStyle) -> (f32, f32) {
    let text = measure_text(
        fonts,
        text,
        style.font_size,
        style.font_families,
        (style.max_width - style.padding_x * 2.0).max(1.0),
        FontStyle::normal(),
    );

    (
        (text.width + style.padding_x * 2.0).min(style.max_width.max(1.0)),
        text.height + style.padding_y * 2.0,
    )
}
