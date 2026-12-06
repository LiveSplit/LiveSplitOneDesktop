//! Actual layout fills for the settings row and the ramp. Both use the same
//! authored axes, alternating rows and opacity. Input belongs to their caller.

use crate::ui::settings_table::{
    fills::{
        color_conversion::color_value_from_settings_color,
        gradient::{Axis, Fill},
    },
    rows::fill_editor::FillEditor,
};
use livesplit_core::settings::Color as SettingsColor;
use livesplit_gui::{
    FontContext, GuiResult,
    drawing::{draw_control_outline, draw_linear_gradient_rect},
    graphics::{Canvas, Color, Paint, Point, Rect},
    icons::FOLDER_OPEN_ICON,
    theme::Appearance,
    widgets::{
        ButtonProps, ColorPickerStyle, Event, Icon, IconStyle, Measure, Update, Widget,
        draw_color_swatch, draw_swatch_content, draw_swatch_frame,
    },
};

// Four equal rows show two repetitions, even in the compact settings cell.
// The ramp uses the same divisions to place its markers and pick a stripe.
pub const ALTERNATING_ROWS: usize = 4;

pub struct Sample {
    editor: FillEditor,
    appearance: Appearance,
    checker: ColorPickerStyle,
    height: f32,
    bounds: Rect,
    image_glyph: Option<Icon>,
}

impl Sample {
    pub fn new(editor: &FillEditor, appearance: Appearance, height: f32) -> Self {
        let image_glyph = editor.image.is_some().then(|| {
            Icon::from_definition(&FOLDER_OPEN_ICON)
                .expect("the bundled folder icon has valid geometry")
                .with_style(folder_style(appearance))
        });
        Self {
            editor: editor.clone(),
            appearance,
            checker: appearance.color_picker_style(),
            height,
            bounds: Rect::new_empty(),
            image_glyph,
        }
    }

    /// A ramp reserves a gutter on the current axis for its fixed stop tabs.
    /// Only non-image fills use this path, so there is no child icon to lay out.
    pub fn fill_bounds(&mut self, bounds: Rect) {
        self.bounds = bounds;
    }

    /// Row openers take their frame from the color picker. Inside the popup
    /// the ramp instead owns its fine outline and the surrounding stop tabs.
    pub fn draw_button(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        appearance: Appearance,
        props: ButtonProps<'_>,
    ) -> GuiResult<()> {
        if appearance != self.appearance {
            self.appearance = appearance;
            self.checker = appearance.color_picker_style();
            if let Some(icon) = &mut self.image_glyph {
                icon.set_style(folder_style(appearance));
            }
        }
        let rect = draw_swatch_frame(
            canvas,
            props.rect,
            &self.checker,
            props.state,
            props.focused,
        );
        if self.bounds != rect {
            <Self as Widget<()>>::layout(self, fonts, rect)?;
        }
        self.draw_fill(canvas, fonts, self.checker.button_inner_radius())
    }

    fn draw_fill(&mut self, canvas: &Canvas, fonts: &FontContext, radius: f32) -> GuiResult<()> {
        let rect = self.bounds;
        if rect.is_empty() {
            return Ok(());
        }
        let (mut kind, mut a, mut b) = self.editor.colors.key();
        if let Some(delta) = kind.delta() {
            // Delta colors follow the running timer. Use core's conversion
            // with a representative ahead color in this static sample.
            const EXAMPLE_DELTA: SettingsColor = SettingsColor::rgba(0.0, 0.8, 0.3, 1.0);
            let (fill, first, second) = Fill::from_gradient(delta.gradient(EXAMPLE_DELTA));
            kind = fill;
            a = color_value_from_settings_color(first);
            b = color_value_from_settings_color(second);
        }
        // The ordinary color picker already owns solid RGBA and fully
        // transparent previews. Resolve timer-dependent colors before choosing
        // the painter so a plain delta color goes through the same path.
        if kind == Fill::Plain || kind == Fill::Transparent {
            let color = if kind == Fill::Transparent {
                a.with_alpha(0.0)
            } else {
                a
            };
            draw_color_swatch(canvas, rect, radius, color, &self.checker);
            return Ok(());
        }

        let show_checkerboard = kind != Fill::Image && (a.a < 1.0 || b.a < 1.0);
        draw_swatch_content(
            canvas,
            rect,
            radius,
            &self.checker,
            show_checkerboard,
            || {
                match kind {
                    Fill::Image => {
                        // An image can leave letterboxing, or just the folder glyph. Keep
                        // that space legible over the color button's contrasting border.
                        solid(canvas, rect, self.appearance.input_fill_color());
                        if let Some(image) = &self.editor.image
                            && image.available()
                        {
                            image.draw(canvas, rect, &self.checker);
                        } else if let Some(icon) = &mut self.image_glyph {
                            <Icon as Widget<()>>::draw(icon, canvas, fonts, false)?;
                        }
                    }
                    Fill::Gradient(axis) => {
                        let end = match axis {
                            Axis::Vertical => Point::new(rect.left, rect.bottom),
                            Axis::Horizontal => Point::new(rect.right, rect.top),
                        };
                        draw_linear_gradient_rect(
                            canvas,
                            rect,
                            (Point::new(rect.left, rect.top), end),
                            &[a.to_color(), b.to_color()],
                            None,
                            false,
                        );
                    }
                    Fill::Alternating => {
                        for i in 0..ALTERNATING_ROWS {
                            let y = |row| {
                                rect.top + rect.height() * row as f32 / ALTERNATING_ROWS as f32
                            };
                            solid(
                                canvas,
                                Rect::new(rect.left, y(i), rect.right, y(i + 1)),
                                if i % 2 == 0 { a } else { b }.to_color(),
                            );
                        }
                    }
                    _ => {}
                }
                Ok(())
            },
        )
    }
}

impl<M> Widget<M> for Sample {
    fn handle_event(&mut self, _: Event<'_>) -> Update<M> {
        Update::none()
    }

    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: self.height,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.bounds = rect;
        if let Some(icon) = &mut self.image_glyph {
            <Icon as Widget<M>>::layout(icon, fonts, rect)?;
        }
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, _: bool) -> GuiResult<()> {
        let radius = self.checker.button_inner_radius();
        self.draw_fill(canvas, fonts, radius)?;
        draw_control_outline(
            canvas,
            self.bounds,
            radius,
            1.0,
            self.appearance.subtle_border_color(),
        );
        Ok(())
    }
}

fn folder_style(appearance: Appearance) -> IconStyle {
    IconStyle {
        size: 18.0,
        color: appearance.text_color(),
        ..Default::default()
    }
}

fn solid(canvas: &Canvas, rect: Rect, color: Color) {
    let mut paint = Paint::default();
    paint.set_color(color);
    canvas.draw_rect(rect, &paint);
}

#[cfg(test)]
mod tests {
    use crate::ui::settings_table::{
        fills::gradient::{Axis, Family, Fill, GradientControls},
        rows::fill_editor::{FillEditor, preview::Sample},
        tests::appearance::{WIDTH, paint},
    };
    use livesplit_core::settings::{Color as SettingsColor, Gradient as SettingsGradient};
    use livesplit_gui::{
        FontContext,
        graphics::{Rect, text::FontMgr},
        theme::Appearance,
    };

    #[test]
    fn sample_paints_the_authored_axis_and_alternating_rows() {
        let colors = GradientControls::from_gradient(
            Family::List,
            SettingsGradient::Vertical(
                SettingsColor::rgba(1.0, 0.0, 0.0, 1.0),
                SettingsColor::rgba(0.0, 0.0, 1.0, 1.0),
            ),
        );
        let fonts = FontContext::new(FontMgr::new());
        let mut sample = Sample::new(&FillEditor::colors(&colors), Appearance::Dark, 80.0);
        for kind in [
            Fill::Gradient(Axis::Horizontal),
            Fill::Gradient(Axis::Vertical),
            Fill::Alternating,
        ] {
            colors.select(kind);
            let pixels = paint(&mut sample, &fonts, Rect::from_wh(80.0, 80.0));
            let red = |x, y| pixels[(y * WIDTH as usize + x) * 4] as i32;
            match kind {
                Fill::Gradient(Axis::Horizontal) => {
                    assert!(red(8usize, 8usize) - red(72, 8) > 160);
                    assert_eq!(red(8, 8), red(8, 72));
                }
                Fill::Gradient(Axis::Vertical) => {
                    assert!(red(8, 8) - red(8, 72) > 160);
                    assert_eq!(red(8, 8), red(72, 8));
                }
                _ => assert_eq!(
                    [red(8, 10), red(8, 30), red(8, 50), red(8, 70)],
                    [255, 0, 255, 0]
                ),
            }
        }
    }
}
