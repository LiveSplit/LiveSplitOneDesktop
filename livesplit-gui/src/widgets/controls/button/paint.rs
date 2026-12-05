//! Paints a button's face: its gradient fill, outline and focus ring, and its
//! label.
//!
//! Painting reads the caller's style and the button's visual state and keeps
//! no state of its own. Which label layout to use, and what a press means,
//! belong to the button widget in the parent module.

use crate::{
    FontContext,
    graphics::{
        Canvas, Color, RRect, Rect,
        drawing::{draw_control_outline, draw_vertical_gradient_rect},
    },
    widgets::controls::button::{ButtonLayout, ButtonProps, ButtonStyle, label::LabelLayout},
};

pub fn draw_button(
    canvas: &Canvas,
    fonts: &FontContext,
    style: &ButtonStyle,
    props: ButtonProps<'_>,
) -> ButtonLayout {
    draw_text_button(canvas, fonts, style, props, LabelLayout::SingleLine)
}

pub(crate) fn draw_text_button(
    canvas: &Canvas,
    fonts: &FontContext,
    style: &ButtonStyle,
    props: ButtonProps<'_>,
    label_layout: LabelLayout,
) -> ButtonLayout {
    let mut layout = draw_button_background(canvas, style, props);
    layout.label_clipped = label_layout.draw(canvas, fonts, style, props);

    layout
}

pub(crate) fn draw_button_background(
    canvas: &Canvas,
    style: &ButtonStyle,
    props: ButtonProps<'_>,
) -> ButtonLayout {
    let (fill_top, fill_bottom) = if !props.enabled {
        (
            style.colors.disabled_fill_top,
            style.colors.disabled_fill_bottom,
        )
    } else if props.state.pressed {
        (
            style.colors.pressed_fill_top,
            style.colors.pressed_fill_bottom,
        )
    } else if props.state.hovered {
        (style.colors.hover_fill_top, style.colors.hover_fill_bottom)
    } else {
        (style.colors.fill_top, style.colors.fill_bottom)
    };

    draw_vertical_gradient_rounded(
        canvas,
        props.rect,
        style.border_radius,
        fill_top,
        fill_bottom,
    );

    draw_control_outline(
        canvas,
        if props.focused {
            props
                .rect
                .with_outset((style.focus_outset, style.focus_outset))
        } else {
            props.rect
        },
        style.border_radius,
        if props.focused {
            style.focused_border_width
        } else {
            style.border_width
        },
        if props.focused {
            style.colors.focused_border
        } else {
            style.colors.border
        },
    );

    ButtonLayout {
        rect: props.rect,
        label_clipped: false,
    }
}

fn draw_vertical_gradient_rounded(
    canvas: &Canvas,
    rect: Rect,
    radius: f32,
    top: Color,
    bottom: Color,
) {
    let save_count = canvas.save();
    canvas.clip_rrect(RRect::new_rect_xy(rect, radius, radius), true);
    draw_vertical_gradient_rect(canvas, rect, top, bottom);
    canvas.restore_to_count(save_count);
}

#[cfg(test)]
mod drawing_tests {
    //! Golden-pixel check for this control's gradient painting.
    use crate::{graphics::drawing::tests, widgets::controls::button::paint};
    use std::io;

    #[test]
    fn vertical_gradient_matches_raster_baseline() -> io::Result<()> {
        tests::assert_gradient_pixels(
            |canvas, rect, top, bottom, _| {
                paint::draw_vertical_gradient_rect(canvas, rect, top, bottom);
            },
            true,
        )
    }
}
