//! The full-width font value shown in a settings row. The ordinary button
//! owns input and opens the chooser. Its face and accessible value both read
//! the retained setting, including changes made while the popup is open.

use crate::{
    layout_fonts,
    windows::settings_table::{Appearance, AppearanceHandle, Lang, font::FontBinding},
};
use livesplit_core::rendering::FontKind;
use livesplit_gui::{
    FontContext, GuiResult,
    graphics::{
        Canvas, Color, Rect,
        text::{LayoutFonts, Paragraph, ParagraphBuilder, ParagraphStyle},
    },
    widgets::{ButtonData, ButtonStyle, Event, Measure, Update, Widget, draw_dropdown_indicator},
};
use std::rc::Rc;

#[derive(Clone)]
pub struct FontValue {
    label: Rc<str>,
    model: FontBinding,
    lang: Lang,
}

impl FontValue {
    pub fn new(label: &str, model: FontBinding, lang: Lang) -> Self {
        Self {
            label: label.into(),
            model,
            lang,
        }
    }
}

impl ButtonData for FontValue {
    fn label(&self) -> &str {
        &self.label
    }

    fn accessibility_value(&self) -> Option<String> {
        Some(self.model.display_name(self.lang))
    }
}

/// Match the adjoining fields' flat fill, state colors, height and disclosure
/// spacing while keeping the activation semantics of a button opening a dialog.
pub fn style(appearance: Appearance) -> ButtonStyle {
    let field = appearance.dropdown_style();
    let mut button = appearance.button_style();
    button.min_width = 0.0;
    button.min_height = field.min_height;
    button.padding_x = field.padding_x;
    button.padding_y = 0.0;
    button.colors.fill_top = field.colors.fill;
    button.colors.fill_bottom = field.colors.fill;
    button.colors.hover_fill_top = field.colors.hover_fill;
    button.colors.hover_fill_bottom = field.colors.hover_fill;
    button.colors.pressed_fill_top = field.colors.pressed_fill;
    button.colors.pressed_fill_bottom = field.colors.pressed_fill;
    button.colors.border = field.colors.border;
    button
}

pub struct Face {
    value: FontValue,
    appearance: AppearanceHandle,
    rect: Rect,
    cached: Option<LabelLayout>,
}

struct LabelLayout {
    fonts: LayoutFonts,
    selection: Option<[Option<usize>; 4]>,
    width: f32,
    color: Color,
    paragraph: Paragraph,
}

impl Face {
    pub fn new(value: FontValue, appearance: &AppearanceHandle) -> Self {
        Self {
            value,
            appearance: appearance.clone(),
            rect: Rect::new_empty(),
            cached: None,
        }
    }
}

impl Widget<FontValue> for Face {
    fn handle_event(&mut self, _: Event<'_>) -> Update<FontValue> {
        Update::none()
    }

    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: self.appearance.get().dropdown_style().min_height,
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, _: bool) -> GuiResult<()> {
        let field = self.appearance.get().dropdown_style();
        let color = field.colors.text;
        let rect = self.rect;
        let width = (rect.width() - field.indicator_size - field.indicator_gap).max(0.0);
        let selection = self.value.model.selection_key();
        if self.cached.as_ref().is_some_and(|c| {
            c.selection != selection
                || c.width != width
                || c.color != color
                || !c.fonts.matches(fonts)
        }) {
            self.cached = None;
        }
        let cached = self.cached.get_or_insert_with(|| {
            let mut line = ParagraphStyle::new();
            line.set_max_lines(Some(1)).set_ellipsis("…");
            let mut builder = ParagraphBuilder::new(&line, fonts.collection());
            let font = self.value.model.selected_font();
            let mut run = layout_fonts::text_style(font.as_ref(), FontKind::Text);
            run.set_color(color).set_font_size(field.font_size);
            builder.push_style(&run);
            builder.add_text(self.value.model.display_name(self.value.lang));
            let mut paragraph = builder.build();
            paragraph.layout(width);
            LabelLayout {
                fonts: LayoutFonts::new(fonts),
                selection,
                width,
                color,
                paragraph,
            }
        });
        canvas.save();
        canvas.clip_rect(
            Rect::from_xywh(rect.left, rect.top, width, rect.height()),
            true,
        );
        cached.paragraph.paint(
            canvas,
            (rect.left, rect.center_y() - cached.paragraph.height() * 0.5),
        );
        canvas.restore();
        let size = field.indicator_size.min(rect.width());
        draw_dropdown_indicator(
            canvas,
            Rect::from_xywh(rect.right - size, rect.center_y() - size * 0.5, size, size),
            field.indicator_stroke_width,
            field.colors.indicator,
        );
        Ok(())
    }
}
