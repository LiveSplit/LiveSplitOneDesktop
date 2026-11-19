//! Fill samples for the setting button, palette and editing surface. A palette
//! tile illustrates its mode even when both retained colors happen to be equal;
//! the larger sample and row always read the actual settings.

use crate::windows::settings_table::{
    Appearance, AppearanceHandle, ColorValue, Label, Lang, SettingsColor, TextBlock,
    TextBlockStyle,
    background::color_value_from_settings_color,
    gradient::{Axis, Fill, GradientControls, Mode},
    rows::fill_editor::FillEditor,
    tr,
};
use livesplit_gui::{
    FontContext, GuiResult,
    drawing::{draw_checkerboard, draw_control_outline, draw_linear_gradient_rect},
    graphics::{Canvas, Color, Paint, Point, RRect, Rect},
    icons::FOLDER_OPEN_ICON,
    widgets::{ColorPickerStyle, Event, Icon, IconStyle, Measure, Update, Widget},
};

pub struct Sample {
    editor: FillEditor,
    tile: Option<Mode>,
    appearance: Appearance,
    live: Option<AppearanceHandle>,
    checker: ColorPickerStyle,
    height: f32,
    bounds: Rect,
    image_glyph: Option<Icon>,
}

impl Sample {
    pub fn new(
        editor: &FillEditor,
        appearance: Appearance,
        height: f32,
        tile: Option<Mode>,
    ) -> Self {
        let image_glyph = (editor.image.is_some() && matches!(tile, None | Some(Mode::Image)))
            .then(|| {
                Icon::from_definition(&FOLDER_OPEN_ICON)
                    .expect("the bundled folder icon has valid geometry")
                    .with_style(folder_style(appearance))
            });
        Self {
            editor: editor.clone(),
            tile,
            appearance,
            live: None,
            checker: appearance.color_picker_style(),
            height,
            bounds: Rect::new_empty(),
            image_glyph,
        }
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
        if let Some(mode) = self.tile {
            kind = mode.initial();
            // Use contrasting theme colors so a gradient tile always shows a ramp.
            a = as_value(self.appearance.link_text_color());
            b = as_value(self.appearance.panel_background_color());
        }
        let radius = self.checker.button_border_radius;
        let count = canvas.save();
        canvas.clip_rrect(RRect::new_rect_xy(rect, radius, radius), true);
        let mut drawn = Ok(());
        if kind == Fill::Image {
            if let Some(image) = &self.editor.image
                && self.tile.is_none()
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
                    // Four equal rows make the alternating pattern visible even in the small tile.
                    const ROWS: usize = 4;
                    for i in 0..ROWS {
                        let y = |row| rect.top + rect.height() * row as f32 / ROWS as f32;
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
        let selected = self
            .tile
            .is_some_and(|mode| mode == Mode::from_fill(self.editor.colors.kind()));
        draw_control_outline(
            canvas,
            rect,
            radius,
            if selected { 3.0 } else { 1.0 },
            if selected {
                self.appearance.focus_border_color()
            } else {
                self.appearance.subtle_border_color()
            },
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

fn as_value(color: Color) -> ColorValue {
    ColorValue::from_rgb8(color.r(), color.g(), color.b())
}

fn solid(canvas: &Canvas, rect: Rect, color: Color) {
    let mut paint = Paint::default();
    paint.set_color(color);
    canvas.draw_rect(rect, &paint);
}

/// Reserve the width of every direction so rotating an equal-color gradient
/// still gives visible feedback without moving its neighboring swap action.
pub struct DirectionCaption {
    colors: GradientControls,
    labels: [TextBlock; 3],
}

impl DirectionCaption {
    pub fn new(colors: &GradientControls, lang: Lang, style: TextBlockStyle) -> Self {
        Self {
            colors: colors.clone(),
            labels: [Label::Plain, Label::Vertical, Label::Horizontal]
                .map(|label| TextBlock::new(tr(label, lang), style.clone())),
        }
    }
}

impl<M> Widget<M> for DirectionCaption {
    fn handle_event(&mut self, _: Event<'_>) -> Update<M> {
        Update::none()
    }

    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        let mut size = Measure {
            width: 0.0,
            height: 0.0,
        };
        for label in &mut self.labels {
            let m = Widget::<M>::measure(label, fonts, width)?;
            size.width = size.width.max(m.width);
            size.height = size.height.max(m.height);
        }
        Ok(size)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        for label in &mut self.labels {
            Widget::<M>::layout(label, fonts, rect)?;
        }
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret: bool) -> GuiResult<()> {
        let i = match self.colors.kind() {
            Fill::Gradient(Axis::Vertical) | Fill::Delta(Some(Axis::Vertical)) => 1,
            Fill::Gradient(Axis::Horizontal) | Fill::Delta(Some(Axis::Horizontal)) => 2,
            _ => 0,
        };
        Widget::<M>::draw(&mut self.labels[i], canvas, fonts, caret)
    }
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
        let mut sample = Sample::new(&FillEditor::colors(&colors), Appearance::Dark, 80.0, None);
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
