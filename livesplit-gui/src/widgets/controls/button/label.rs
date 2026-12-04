//! Measurement and painting for text button faces. Callers supply the full
//! label for both operations. Interaction and accessibility stay with the button.

use crate::{
    FontContext,
    graphics::{Canvas, Color, Point, Rect, text::TextAlign},
    widgets::{
        ButtonProps, ButtonStyle, Measure,
        content::typography::{
            build_ellipsized_line, build_paragraph_aligned, intrinsic_line, intrinsic_size,
            make_text_style, measure_text,
        },
    },
};

/// A wrapping button requests enough height for its translated label. All
/// fixed-height buttons, including custom controls using the button painter,
/// use a single line.
#[derive(Clone, Copy)]
pub(crate) enum LabelLayout {
    SingleLine,
    WrapToFit { max_height: f32 },
}

impl LabelLayout {
    pub(crate) fn measure(
        self,
        fonts: &FontContext,
        style: &ButtonStyle,
        label: &str,
        width: f32,
    ) -> Measure {
        let text = match self {
            Self::SingleLine => {
                measure_single_line(fonts, label, style.font_size, style.font_families)
            }
            Self::WrapToFit { max_height } => {
                let mut wrapped = measure_text(
                    fonts,
                    label,
                    style.font_size,
                    style.font_families,
                    (width - style.padding_x * 2.0).max(1.0),
                    false,
                    false,
                );
                let available = (max_height - 2.0 * style.padding_y).max(0.0);
                if wrapped.height > available {
                    // Keep the constrained width used by flex. Painting already
                    // falls back to one ellipsized line when wrapping cannot fit.
                    wrapped.height =
                        measure_single_line(fonts, label, style.font_size, style.font_families)
                            .height
                            .min(available);
                }
                wrapped
            }
        };
        Measure {
            width: (text.width + style.padding_x * 2.0).max(style.min_width),
            height: (text.height + style.padding_y * 2.0).max(style.min_height),
        }
    }

    pub(crate) fn draw(
        self,
        canvas: &Canvas,
        fonts: &FontContext,
        style: &ButtonStyle,
        props: ButtonProps<'_>,
    ) -> bool {
        let bounds = Rect::from_xywh(
            props.rect.left + style.padding_x,
            props.rect.top,
            (props.rect.width() - 2.0 * style.padding_x).max(0.0),
            props.rect.height(),
        );
        let color = props.state.text_color(&style.colors, props.enabled);
        if matches!(self, Self::WrapToFit { .. }) {
            let paragraph = build_paragraph_aligned(
                fonts,
                props.label,
                style.font_size,
                style.font_families,
                color,
                bounds.width(),
                false,
                false,
                TextAlign::Center,
            );
            // A parent can still allocate less height than requested. Avoid
            // showing fragments of a second line in that case.
            if paragraph.height() <= bounds.height() {
                let save = canvas.save();
                canvas.clip_rect(bounds, true);
                paragraph.paint(
                    canvas,
                    Point::new(bounds.left, bounds.center_y() - paragraph.height() * 0.5),
                );
                canvas.restore_to_count(save);
                return false;
            }
        }
        draw_single_line(
            canvas,
            fonts,
            props.label,
            style.font_size,
            style.font_families,
            color,
            bounds,
        )
    }
}

/// The natural size of an ordinary or segmented button caption before padding.
pub(crate) fn measure_single_line(
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    families: &[&str],
) -> Measure {
    if text.is_empty() {
        return Measure::default();
    }
    let style = make_text_style(font_size, families, Color::WHITE);
    intrinsic_size(&intrinsic_line(fonts, text, &style))
}

/// Ordinary and segmented buttons center one ellipsized line within their
/// padded content box. Even a box narrower than the ellipsis contains its ink.
pub(crate) fn draw_single_line(
    canvas: &Canvas,
    fonts: &FontContext,
    text: &str,
    font_size: f32,
    families: &[&str],
    color: Color,
    bounds: Rect,
) -> bool {
    if text.is_empty() || bounds.is_empty() {
        return !text.is_empty();
    }
    let line = build_ellipsized_line(fonts, text, font_size, families, color, bounds.width());
    let origin = Point::new(
        bounds.left + ((bounds.width() - line.longest_line()) * 0.5).max(0.0),
        bounds.top + ((bounds.height() - line.height()) * 0.5).max(0.0),
    );
    let save = canvas.save();
    canvas.clip_rect(bounds, true);
    line.paint(canvas, origin);
    canvas.restore_to_count(save);
    line.is_truncated()
}
