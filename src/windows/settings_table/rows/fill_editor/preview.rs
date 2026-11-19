//! Actual layout fills for the settings row and the ramp. Both use the same
//! authored axes, alternating rows and opacity. Input belongs to their caller.

use crate::windows::settings_table::{
    Appearance, AppearanceHandle, SettingsColor,
    background::color_value_from_settings_color,
    gradient::{Axis, Fill},
    rows::fill_editor::FillEditor,
};
use livesplit_gui::{
    FontContext, GuiResult,
    drawing::{draw_checkerboard, draw_control_outline, draw_linear_gradient_rect},
    graphics::{Canvas, Color, Paint, Point, RRect, Rect},
    icons::FOLDER_OPEN_ICON,
    widgets::{ColorPickerStyle, Event, Icon, IconStyle, Measure, Update, Widget},
};

// Four equal rows show two repetitions, even in the compact settings cell.
// The ramp uses the same divisions to place its markers and pick a stripe.
pub const ALTERNATING_ROWS: usize = 4;

pub struct Sample {
    editor: FillEditor,
    appearance: Appearance,
    live: Option<AppearanceHandle>,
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
            live: None,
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

    pub fn with_appearance(mut self, live: &AppearanceHandle) -> Self {
        self.live = Some(live.clone());
        self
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
        let rect = self.bounds;
        if rect.is_empty() {
            return Ok(());
        }
        if let Some(appearance) = self.live.as_ref().map(AppearanceHandle::get)
            && appearance != self.appearance
        {
            self.appearance = appearance;
            self.checker = appearance.color_picker_style();
            if let Some(icon) = &mut self.image_glyph {
                icon.set_style(folder_style(appearance));
            }
        }
        let (mut kind, mut a, mut b) = self.editor.colors.key();
        let radius = self.checker.button_border_radius;
        let count = canvas.save();
        canvas.clip_rrect(RRect::new_rect_xy(rect, radius, radius), true);
        let mut drawn = Ok(());
        if kind == Fill::Image {
            if let Some(image) = &self.editor.image
                && image.available()
            {
                image.draw(canvas, rect, &self.checker);
            } else if let Some(icon) = &mut self.image_glyph {
                drawn = <Icon as Widget<M>>::draw(icon, canvas, fonts, false);
            }
        } else {
            if let Some(delta) = kind.delta() {
                // Delta colors follow the running timer. Use core's conversion
                // with a representative ahead color in this static sample.
                const EXAMPLE_DELTA: SettingsColor = SettingsColor::rgba(0.0, 0.8, 0.3, 1.0);
                let (fill, first, second) = Fill::from_gradient(delta.gradient(EXAMPLE_DELTA));
                kind = fill;
                a = color_value_from_settings_color(first);
                b = color_value_from_settings_color(second);
            }
            if kind == Fill::Transparent || a.a < 1.0 || (kind != Fill::Plain && b.a < 1.0) {
                draw_checkerboard(
                    canvas,
                    rect,
                    self.checker.checker_size,
                    self.checker.colors.checker_light,
                    self.checker.colors.checker_dark,
                );
            }
            match kind {
                Fill::Plain => solid(canvas, rect, a.to_color()),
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
                        let y =
                            |row| rect.top + rect.height() * row as f32 / ALTERNATING_ROWS as f32;
                        solid(
                            canvas,
                            Rect::new(rect.left, y(i), rect.right, y(i + 1)),
                            if i % 2 == 0 { a } else { b }.to_color(),
                        );
                    }
                }
                _ => {}
            }
        }
        canvas.restore_to_count(count);
        drawn?;
        draw_control_outline(
            canvas,
            rect,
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
    use crate::windows::settings_table::{
        Appearance, SettingsColor, SettingsGradient,
        appearance_tests::{WIDTH, paint},
        gradient::{Axis, Family, Fill, GradientControls},
        rows::fill_editor::{FillEditor, preview::Sample},
    };
    use livesplit_gui::{
        FontContext,
        graphics::{Rect, text::FontMgr},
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
