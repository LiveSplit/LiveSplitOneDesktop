//! Color-picker canvas composition using borrowed control geometry.
//!
//! The retained form paints its text fields; popup coordination owns color and
//! native effects. Callers provide current logical dimensions, fonts and resolved
//! appearance. Control paint retains request colors without reading preferences.

use crate::{
    FontContext, GuiResult,
    color_model::{ColorValue, PREDEFINED_COLORS, hsv_to_rgb, rgb_to_hsv},
    drawing,
    graphics::{
        Canvas, Color, Paint, Point, RRect, Rect, Size,
        paint::{Cap, Join, Style},
    },
    popup_runtime::{
        color_picker::{
            ColorPickerPopup,
            geometry::{ColorPickerGeometry, SLIDER_KNOB_RADIUS, slider_value_to_x},
            inputs::color_picker_text_input_style,
        },
        drawing::{
            build_paragraph, clip_to_popup_panel, draw_divider, draw_popup_border,
            draw_popup_panel_fill, draw_popup_shadow,
        },
        material::PopupSurface,
    },
    text_input::TextInputStyle,
    theme::FONT_FAMILIES,
    widgets::ColorPickerStyle,
};

#[cfg(test)]
mod drawing_tests;

impl ColorPickerPopup {
    pub(crate) fn render(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        width: f32,
        height: f32,
        caret_visible: bool,
        surface: PopupSurface,
    ) -> GuiResult<()> {
        let (appearance, material) = (surface.appearance, surface.material);
        // Over a native material the caller's colors, chosen for an opaque
        // panel, misbehave: borders nearly vanish and opaque channel fields
        // read as solid tiles. Dividers, outlines and field borders then use
        // the material's edge color, and fields a translucent fill, like the
        // menus' action buttons. Focus and invalid colors carry state and stay.
        // On an opaque backdrop every color stays as given. The style holds no
        // heap data, so this per-frame copy does not allocate.
        let backdrop = surface.backdrop_for(self.request.style.colors.popup_fill);
        let mut style = self.request.style.clone();
        let adjusted = &mut style.colors;
        adjusted.popup_border = backdrop.edge(adjusted.popup_border);
        adjusted.input_border = backdrop.edge(adjusted.input_border);
        adjusted.input_fill = backdrop.fill(adjusted.input_fill);
        let style = &style;
        let colors = &style.colors;
        let mode = self.inputs.mode();
        let geometry = ColorPickerGeometry::new(style, self.request.logical_width as f32, mode);
        let color = self.current_color();
        let (h, s, v) = rgb_to_hsv(color);

        canvas.clear(Color::TRANSPARENT);
        let panel_rect = Rect::from_xywh(0.0, 0.0, width, height);
        let _panel = clip_to_popup_panel(canvas, panel_rect, style.popup_border_radius);

        draw_popup_shadow(
            canvas,
            Rect::from_xywh(
                panel_rect.left + style.popup_shadow_offset.x,
                panel_rect.top + style.popup_shadow_offset.y,
                panel_rect.width(),
                panel_rect.height(),
            ),
            style.popup_border_radius,
            style.popup_shadow,
            true,
            material,
        );

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(colors.popup_fill);
        draw_popup_panel_fill(
            canvas,
            panel_rect,
            style.popup_border_radius,
            &fill,
            backdrop,
        );

        draw_popup_border(
            canvas,
            panel_rect,
            style.popup_border_radius,
            style.popup_border_width,
            colors.popup_border,
            true,
            backdrop,
        );

        draw_saturation_value(
            canvas,
            geometry.gradient_rect(width, height),
            (h, s, v),
            colors.cursor_outline,
        );

        let divider1_y = geometry.divider1_y(width, height);
        draw_divider(canvas, width, divider1_y, colors.popup_border);

        draw_color_preview(canvas, geometry.preview_rect(height), color, style);

        draw_color_sliders(canvas, &geometry, Size::new(width, height), color, h);

        self.inputs.draw(
            canvas,
            fonts,
            &geometry,
            Size::new(width, height),
            appearance,
            caret_visible,
        );

        draw_mode_toggle_button(
            canvas,
            geometry.mode_button_rect(width, height),
            self.hovered_mode_button,
            &color_picker_text_input_style(style, false, appearance),
            backdrop.hover_row(appearance.hover_row_color()),
            colors.text,
        );

        for index in 0..mode.input_count() {
            let input_rect = geometry.input_rect(index, width, height);

            let caption = build_paragraph(
                fonts,
                mode.input_caption(index),
                12.0,
                FONT_FAMILIES,
                colors.muted_text,
                input_rect.width(),
            );

            caption.paint(
                canvas,
                Point::new(
                    input_rect.left
                        + ((input_rect.width() - caption.longest_line()) * 0.5).max(0.0),
                    input_rect.bottom + 4.0,
                ),
            );
        }

        let divider2_y = geometry.divider2_y(width, height);
        draw_divider(canvas, width, divider2_y, colors.popup_border);

        draw_swatches(
            canvas,
            &geometry,
            Size::new(width, height),
            self.hovered_swatch,
        );

        Ok(())
    }
}

fn draw_saturation_value(
    canvas: &Canvas,
    gradient_rect: Rect,
    hsv: (f32, f32, f32),
    cursor_outline: Color,
) {
    let (h, s, v) = hsv;
    let (hue_r, hue_g, hue_b) = hsv_to_rgb(h, 1.0, 1.0);

    let mut hue_fill = Paint::default();
    hue_fill.set_anti_alias(true);
    hue_fill.set_color(ColorValue::new(hue_r, hue_g, hue_b, 1.0).to_color());
    canvas.draw_rect(gradient_rect, &hue_fill);
    draw_horizontal_alpha_gradient(canvas, gradient_rect, Color::WHITE, 1.0, 0.0);
    draw_vertical_alpha_gradient(canvas, gradient_rect, Color::BLACK, 0.0, 1.0);

    let cursor_center = Point::new(
        gradient_rect.left + s * gradient_rect.width(),
        gradient_rect.top + (1.0 - v) * gradient_rect.height(),
    );

    let mut cursor_outer = Paint::default();
    cursor_outer.set_anti_alias(true);
    cursor_outer.set_style(Style::Stroke);
    cursor_outer.set_stroke_width(2.0);
    cursor_outer.set_color(cursor_outline);
    canvas.draw_circle(cursor_center, 6.0, &cursor_outer);
    let mut cursor_inner = Paint::default();
    cursor_inner.set_anti_alias(true);
    cursor_inner.set_style(Style::Stroke);
    cursor_inner.set_stroke_width(1.0);
    cursor_inner.set_color(Color::WHITE);
    canvas.draw_circle(cursor_center, 5.0, &cursor_inner);
}

fn draw_color_preview(
    canvas: &Canvas,
    preview_rect: Rect,
    color: ColorValue,
    style: &ColorPickerStyle,
) {
    let colors = &style.colors;

    draw_checkerboard_oval(
        canvas,
        preview_rect,
        style.checker_size,
        colors.checker_light,
        colors.checker_dark,
    );

    let mut preview_fill = Paint::default();
    preview_fill.set_anti_alias(true);
    preview_fill.set_color(color.to_color());
    canvas.draw_oval(preview_rect, &preview_fill);
    let mut preview_border = Paint::default();
    preview_border.set_anti_alias(true);
    preview_border.set_style(Style::Stroke);
    preview_border.set_stroke_width(1.0);
    preview_border.set_color(colors.popup_border);
    canvas.draw_oval(preview_rect, &preview_border);
}

fn draw_color_sliders(
    canvas: &Canvas,
    geometry: &ColorPickerGeometry<'_>,
    size: Size,
    color: ColorValue,
    h: f32,
) {
    let style = geometry.style;
    let colors = &style.colors;
    let Size { width, height } = size;

    let hue_rect = geometry.hue_rect(width, height);
    draw_hue_slider(canvas, hue_rect);

    draw_slider_knob(
        canvas,
        Point::new(slider_value_to_x(hue_rect, h / 360.0), hue_rect.center_y()),
        colors.slider_knob,
        colors.slider_knob_border,
    );

    let alpha_rect = geometry.alpha_rect(width, height);

    draw_checkerboard_rounded(
        canvas,
        alpha_rect,
        style.checker_size,
        colors.checker_light,
        colors.checker_dark,
    );

    draw_alpha_color_slider(canvas, alpha_rect, color);

    draw_slider_knob(
        canvas,
        Point::new(
            slider_value_to_x(alpha_rect, color.a),
            alpha_rect.center_y(),
        ),
        colors.slider_knob,
        colors.slider_knob_border,
    );
}

fn draw_swatches(
    canvas: &Canvas,
    geometry: &ColorPickerGeometry<'_>,
    size: Size,
    hovered_swatch: Option<usize>,
) {
    let style = geometry.style;
    let colors = &style.colors;
    let Size { width, height } = size;

    for (index, swatch) in PREDEFINED_COLORS.iter().enumerate() {
        let rect = geometry.swatch_rect(index, width, height);

        draw_checkerboard_oval(
            canvas,
            rect,
            style.checker_size * 0.5,
            colors.checker_light,
            colors.checker_dark,
        );

        let mut swatch_fill = Paint::default();
        swatch_fill.set_anti_alias(true);
        swatch_fill.set_color(swatch.to_color());
        canvas.draw_oval(rect, &swatch_fill);
        let mut swatch_border = Paint::default();
        swatch_border.set_anti_alias(true);
        swatch_border.set_style(Style::Stroke);
        swatch_border.set_stroke_width(if hovered_swatch == Some(index) {
            2.0
        } else {
            1.0
        });
        swatch_border.set_color(if hovered_swatch == Some(index) {
            colors.input_focus_border
        } else {
            colors.popup_border
        });
        canvas.draw_oval(rect, &swatch_border);
    }
}

fn draw_checkerboard_oval(canvas: &Canvas, rect: Rect, cell_size: f32, light: Color, dark: Color) {
    let save_count = canvas.save();

    canvas.clip_rrect(
        RRect::new_rect_xy(rect, rect.width() * 0.5, rect.height() * 0.5),
        true,
    );

    drawing::draw_checkerboard(canvas, rect, cell_size, light, dark);
    canvas.restore_to_count(save_count);
}

fn draw_checkerboard_rounded(
    canvas: &Canvas,
    rect: Rect,
    cell_size: f32,
    light: Color,
    dark: Color,
) {
    let radius = rect.height() * 0.5;
    let save_count = canvas.save();
    canvas.clip_rrect(RRect::new_rect_xy(rect, radius, radius), true);
    drawing::draw_checkerboard(canvas, rect, cell_size, light, dark);
    canvas.restore_to_count(save_count);
}

fn draw_hue_slider(canvas: &Canvas, rect: Rect) {
    let colors = [
        Color::from_rgb(255, 0, 0),
        Color::from_rgb(255, 255, 0),
        Color::from_rgb(0, 255, 0),
        Color::from_rgb(0, 255, 255),
        Color::from_rgb(0, 0, 255),
        Color::from_rgb(255, 0, 255),
        Color::from_rgb(255, 0, 0),
    ];
    let positions = [
        0.0,
        1.0 / 6.0,
        2.0 / 6.0,
        3.0 / 6.0,
        4.0 / 6.0,
        5.0 / 6.0,
        1.0,
    ];

    draw_linear_gradient_rounded(
        canvas,
        rect,
        Point::new(rect.left, rect.center_y()),
        Point::new(rect.right, rect.center_y()),
        &colors,
        Some(&positions),
    );
}

fn draw_alpha_color_slider(canvas: &Canvas, rect: Rect, color: ColorValue) {
    let colors = [
        color.with_alpha(0.0).to_color(),
        color.with_alpha(1.0).to_color(),
    ];
    let positions = [0.0, 1.0];

    draw_linear_gradient_rounded(
        canvas,
        rect,
        Point::new(rect.left, rect.center_y()),
        Point::new(rect.right, rect.center_y()),
        &colors,
        Some(&positions),
    );
}

fn draw_horizontal_alpha_gradient(
    canvas: &Canvas,
    rect: Rect,
    color: Color,
    start_alpha: f32,
    end_alpha: f32,
) {
    let colors = [
        Color::from_argb(
            (start_alpha * 255.0).round() as u8,
            color.r(),
            color.g(),
            color.b(),
        ),
        Color::from_argb(
            (end_alpha * 255.0).round() as u8,
            color.r(),
            color.g(),
            color.b(),
        ),
    ];
    let positions = [0.0, 1.0];

    draw_linear_gradient_rect(
        canvas,
        rect,
        Point::new(rect.left, rect.center_y()),
        Point::new(rect.right, rect.center_y()),
        &colors,
        Some(&positions),
    );
}

fn draw_vertical_alpha_gradient(
    canvas: &Canvas,
    rect: Rect,
    color: Color,
    start_alpha: f32,
    end_alpha: f32,
) {
    let colors = [
        Color::from_argb(
            (start_alpha * 255.0).round() as u8,
            color.r(),
            color.g(),
            color.b(),
        ),
        Color::from_argb(
            (end_alpha * 255.0).round() as u8,
            color.r(),
            color.g(),
            color.b(),
        ),
    ];
    let positions = [0.0, 1.0];

    draw_linear_gradient_rect(
        canvas,
        rect,
        Point::new(rect.center_x(), rect.top),
        Point::new(rect.center_x(), rect.bottom),
        &colors,
        Some(&positions),
    );
}

fn draw_linear_gradient_rect<const N: usize>(
    canvas: &Canvas,
    rect: Rect,
    start: Point,
    end: Point,
    colors: &[Color; N],
    positions: Option<&[f32; N]>,
) {
    drawing::draw_linear_gradient_rect(canvas, rect, (start, end), colors, positions, true);
}

fn draw_linear_gradient_rounded<const N: usize>(
    canvas: &Canvas,
    rect: Rect,
    start: Point,
    end: Point,
    colors: &[Color; N],
    positions: Option<&[f32; N]>,
) {
    let radius = rect.height() * 0.5;
    let save_count = canvas.save();
    canvas.clip_rrect(RRect::new_rect_xy(rect, radius, radius), true);
    draw_linear_gradient_rect(canvas, rect, start, end, colors, positions);
    canvas.restore_to_count(save_count);
}

fn draw_slider_knob(canvas: &Canvas, center: Point, fill_color: Color, border_color: Color) {
    let mut fill = Paint::default();
    fill.set_anti_alias(true);
    fill.set_color(fill_color);
    canvas.draw_circle(center, SLIDER_KNOB_RADIUS, &fill);

    let mut border = Paint::default();
    border.set_anti_alias(true);
    border.set_style(Style::Stroke);
    border.set_stroke_width(1.5);
    border.set_color(border_color);
    canvas.draw_circle(center, SLIDER_KNOB_RADIUS, &border);
}

/// The representation toggle sits in the row of channel fields, so it shares
/// their chrome (fill, border color, width and radius) in every theme, with
/// the popup's row hover tint layered over it. A bare outline would read as a
/// disabled or decorative element beside the fields.
fn draw_mode_toggle_button(
    canvas: &Canvas,
    rect: Rect,
    hovered: bool,
    field: &TextInputStyle,
    hover: Color,
    icon_color: Color,
) {
    let radius = field.border_radius;
    let mut fill = Paint::default();
    fill.set_anti_alias(true);
    fill.set_color(field.colors.fill);
    canvas.draw_round_rect(rect, radius, radius, &fill);

    if hovered {
        fill.set_color(hover);
        canvas.draw_round_rect(rect, radius, radius, &fill);
    }

    drawing::draw_control_outline(
        canvas,
        rect,
        radius,
        field.border_width,
        field.colors.border,
    );

    let mut icon = Paint::default();
    icon.set_anti_alias(true);
    icon.set_style(Style::Stroke);
    icon.set_stroke_width(1.5);
    icon.set_stroke_cap(Cap::Round);
    icon.set_stroke_join(Join::Round);
    icon.set_color(icon_color);

    let center_x = rect.center_x();
    let upper_mid_y = rect.top + rect.height() * 0.30;
    let lower_mid_y = rect.top + rect.height() * 0.70;
    let half_width = 3.5;
    let half_height = 2.0;

    canvas.draw_line(
        Point::new(center_x - half_width, upper_mid_y + half_height),
        Point::new(center_x, upper_mid_y - half_height),
        &icon,
    );

    canvas.draw_line(
        Point::new(center_x, upper_mid_y - half_height),
        Point::new(center_x + half_width, upper_mid_y + half_height),
        &icon,
    );

    canvas.draw_line(
        Point::new(center_x - half_width, lower_mid_y - half_height),
        Point::new(center_x, lower_mid_y + half_height),
        &icon,
    );

    canvas.draw_line(
        Point::new(center_x, lower_mid_y + half_height),
        Point::new(center_x + half_width, lower_mid_y - half_height),
        &icon,
    );
}
