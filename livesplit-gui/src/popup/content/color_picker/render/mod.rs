//! Color-picker canvas composition using borrowed control geometry.
//!
//! The retained form paints its text fields; popup coordination owns color and
//! native effects. Callers provide current logical dimensions, fonts and resolved
//! appearance. Control paint retains request colors without reading preferences.

use crate::{
    FontContext, GuiResult,
    appearance::theme::{Appearance, FONT_FAMILIES},
    graphics::{
        Canvas, Color, Paint, Point, RRect, Rect, Size,
        color::editing::ColorValue,
        drawing::{
            self,
            color::{
                draw_alpha_color_slider, draw_checkerboard_rounded, draw_hue_slider,
                draw_saturation_value,
            },
            slider::{draw_slider_knob, slider_value_to_x},
        },
        paint::{Cap, Join, Style},
    },
    popup::{
        content::color_picker::{
            ColorPickerPopup,
            feedback::Feedback,
            fields::color_picker_text_input_style,
            geometry::ColorPickerGeometry,
            navigation::{ColorAction, Focus, Target},
        },
        drawing::{
            build_paragraph, clip_to_popup_panel, draw_divider, draw_popup_border,
            draw_popup_panel_fill, draw_popup_shadow,
            material::{Backdrop, PopupSurface},
        },
    },
    text::editor::TextInputStyle,
    widgets::{ColorPickerStyle, Widget},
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
        let material = surface.material;
        let style = &self.request.style;
        let colors = &style.colors;
        let backdrop = surface.backdrop_for(colors.popup_fill);
        canvas.clear(Color::TRANSPARENT);
        let panel_rect = Rect::from_xywh(0.0, 0.0, width, height);
        let radius = surface.chrome.radius(style.popup_border_radius);
        let _panel = clip_to_popup_panel(canvas, panel_rect, radius);

        draw_popup_shadow(
            canvas,
            Rect::from_xywh(
                panel_rect.left + style.popup_shadow_offset.x,
                panel_rect.top + style.popup_shadow_offset.y,
                panel_rect.width(),
                panel_rect.height(),
            ),
            radius,
            style.popup_shadow,
            surface.chrome.shadow(true),
            material,
        );

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(colors.popup_fill);
        draw_popup_panel_fill(canvas, panel_rect, radius, &fill, backdrop);

        draw_popup_border(
            canvas,
            panel_rect,
            radius,
            style.popup_border_width,
            backdrop.edge(colors.popup_border),
            surface.chrome.border,
            backdrop,
        );

        self.render_controls(
            canvas,
            fonts,
            Size::new(width, height),
            caret_visible,
            surface.appearance,
            backdrop,
        )
    }

    /// The host paints its panel once. Both hosts then call this method for
    /// the complete color editor, including native text bodies and presets.
    pub(crate) fn render_controls(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        size: Size,
        caret_visible: bool,
        appearance: Appearance,
        backdrop: Backdrop,
    ) -> GuiResult<()> {
        let Size { width, height } = size;
        let mut style = self.request.style.clone();
        let adjusted = &mut style.colors;
        // On glass, the fields and dividers use the same material treatment
        // as menu actions. Keep focus and invalid colors legible on both hosts.
        adjusted.popup_border = backdrop.edge(adjusted.popup_border);
        adjusted.input_border = backdrop.edge(adjusted.input_border);
        adjusted.input_fill = backdrop.fill(adjusted.input_fill);
        let style = &style;
        let colors = &style.colors;
        let mode = self.inputs.borrow().mode();
        let geometry = ColorPickerGeometry::new(style, self.request.logical_width as f32, mode)
            .at(self.origin);
        let color = self.current_color();
        let (h, s, v) = self.draft.hsv();

        draw_saturation_value(
            canvas,
            geometry.gradient_rect(width, height),
            (h, s, v),
            colors.cursor_outline,
        );

        let divider1_y = geometry.divider1_y(width, height);
        draw_divider(
            canvas,
            self.origin.x,
            width,
            divider1_y,
            colors.popup_border,
        );

        let preview = geometry.preview_rect(height);
        draw_color_preview(canvas, preview, color, style);
        if self.hovered_control() == Some(Target::Action(ColorAction::Copy))
            || self.focus == Focus::Visible(Target::Action(ColorAction::Copy))
        {
            // A white glyph over a half-black wash stays legible even on a
            // white swatch or a checkerboard. At rest the authored color is exact.
            let mut wash = Paint::default();
            wash.set_anti_alias(true);
            wash.set_color(Color::from_argb(128, 0, 0, 0));
            canvas.draw_oval(preview, &wash);
            let icon = if self.copy_confirmed() {
                &mut self.check_icon
            } else {
                &mut self.copy_icon
            };
            Widget::<()>::draw(icon, canvas, fonts, false)?;
        }
        let sampler = geometry.eyedropper_rect(height);
        if self.hovered_control() == Some(Target::Action(ColorAction::Sample)) {
            let mut fill = Paint::default();
            fill.set_color(backdrop.hover_row(appearance.hover_row_color()));
            canvas.draw_round_rect(
                sampler,
                style.button_border_radius,
                style.button_border_radius,
                &fill,
            );
        }
        draw_pipette(canvas, sampler, colors.text);
        draw_color_sliders(canvas, &geometry, Size::new(width, height), color, h);

        self.inputs.borrow_mut().draw(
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
            self.hovered_control() == Some(Target::Action(ColorAction::Format)),
            &color_picker_text_input_style(style, false, appearance),
            backdrop.hover_row(appearance.hover_row_color()),
            colors.text,
        );

        for index in 0..mode.input_count() {
            let caption_rect = geometry.caption_rect(index, width, height);

            let caption = build_paragraph(
                fonts,
                mode.input_caption(index),
                style.caption_font_size,
                FONT_FAMILIES,
                colors.muted_text,
                caption_rect.width(),
            );

            caption.paint(
                canvas,
                Point::new(
                    caption_rect.left
                        + ((caption_rect.width() - caption.longest_line()) * 0.5).max(0.0),
                    caption_rect.top,
                ),
            );
        }

        let divider2_y = geometry.divider2_y(width, height);
        draw_divider(
            canvas,
            self.origin.x,
            width,
            divider2_y,
            colors.popup_border,
        );

        draw_swatches(
            canvas,
            &geometry,
            Size::new(width, height),
            &self.palette_feedback,
            color,
        );

        if let Focus::Visible(target) = self.focus {
            draw_focus_ring(canvas, target, self, style);
        }
        Ok(())
    }
}

/// Custom-painted controls supply their shape. The theme owns the weight and
/// ink so keyboard focus matches ordinary buttons in both popup hosts.
fn draw_focus_ring(
    canvas: &Canvas,
    target: Target,
    picker: &ColorPickerPopup,
    style: &ColorPickerStyle,
) {
    let rect = target.rect(picker);
    let weight = style.focused_border_width;
    let (outset, radius) = match target {
        // Keep all of the circular preview visible inside its outline.
        Target::Action(ColorAction::Copy | ColorAction::Preset(_)) => (weight, rect.width()),
        Target::Action(ColorAction::Sample) => (0.0, style.button_border_radius),
        Target::Channel(_) | Target::Action(ColorAction::Format) => {
            (weight * 0.5, style.button_border_radius)
        }
        Target::Field(_) => return, // The retained text editor paints its own focus.
    };
    drawing::draw_control_outline(
        canvas,
        rect.with_outset((outset, outset)),
        radius,
        weight,
        style.colors.input_focus_border,
    );
}

/// The pipette is drawn on a 16-unit grid, centered on the same bounds used
/// by pointer input and accessibility. The wider stroke forms its rubber bulb.
fn draw_pipette(canvas: &Canvas, bounds: Rect, color: Color) {
    let point =
        |x: f32, y: f32| Point::new(bounds.center_x() + x - 8.0, bounds.center_y() + y - 8.0);
    let mut ink = Paint::default();
    ink.set_color(color);
    ink.set_anti_alias(true);
    ink.set_stroke_cap(Cap::Round);
    ink.set_stroke_width(1.5);
    for (a, b) in [
        ((1., 15.), (2., 11.)),
        ((2., 11.), (9., 4.)),
        ((1., 15.), (5., 14.)),
        ((5., 14.), (12., 7.)),
        ((8., 3.), (13., 8.)),
    ] {
        canvas.draw_line(point(a.0, a.1), point(b.0, b.1), &ink);
    }
    ink.set_stroke_width(4.0);
    canvas.draw_line(point(11., 5.), point(14., 2.), &ink);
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
    feedback: &Feedback,
    color: ColorValue,
) {
    let style = geometry.style;
    let colors = &style.colors;
    let Size { width, height } = size;

    for (index, preset) in geometry.palette.iter().enumerate() {
        // The web button keeps its bottom edge anchored while pressed. Hit
        // testing and the circular keyboard outline use the resting bounds.
        const PRESS_TRAVEL: f32 = 3.0;
        const HOVER_BORDER: f32 = 3.0;
        let face = feedback.swatch(preset);
        let mut rect = geometry.swatch_rect(index, width, height);
        rect.top += PRESS_TRAVEL * face.press;

        draw_checkerboard_oval(
            canvas,
            rect,
            style.checker_size * 0.5,
            colors.checker_light,
            colors.checker_dark,
        );

        let mut swatch_fill = Paint::default();
        swatch_fill.set_anti_alias(true);
        swatch_fill.set_color(preset.apply(color).to_color());
        canvas.draw_oval(rect, &swatch_fill);
        let mut swatch_border = Paint::default();
        swatch_border.set_anti_alias(true);
        swatch_border.set_style(Style::Stroke);
        swatch_border.set_stroke_width(1.0);
        swatch_border.set_color(colors.popup_border);
        canvas.draw_oval(rect.with_inset((0.5, 0.5)), &swatch_border);
        if face.hover > 0.0 {
            let ink = colors.button_hover_border;
            swatch_border.set_color(ink.with_a((f32::from(ink.a()) * face.hover).round() as u8));
            swatch_border.set_stroke_width(HOVER_BORDER);
            let inset = HOVER_BORDER * 0.5;
            canvas.draw_oval(rect.with_inset((inset, inset)), &swatch_border);
        }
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
