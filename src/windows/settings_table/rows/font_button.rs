//! The full-width font value shown in a settings row. The ordinary button
//! owns input and opens the chooser. Its face and accessible value both read
//! the retained setting, including changes made while the popup is open.

use crate::{
    layout_fonts,
    windows::settings_table::{Appearance, Lang, font::FontBinding},
};
use livesplit_core::rendering::FontKind;
use livesplit_gui::{
    FontContext, GuiResult,
    graphics::{
        Canvas, Color,
        text::{LayoutFonts, Paragraph, ParagraphBuilder, ParagraphStyle},
    },
    widgets::{ButtonData, ButtonProps, DropdownLayout},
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

#[derive(Default)]
pub struct Face {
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
    pub fn draw(
        &mut self,
        value: &FontValue,
        canvas: &Canvas,
        fonts: &FontContext,
        appearance: Appearance,
        props: ButtonProps<'_>,
    ) -> GuiResult<()> {
        let field = appearance.dropdown_style();
        let color = field.colors.text;
        let layout = DropdownLayout::new(props.rect, &field);
        let width = layout.value_rect.width();
        let selection = value.model.selection_key();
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
            let font = value.model.selected_font();
            let mut run = layout_fonts::text_style(font.as_ref(), FontKind::Text);
            run.set_color(color).set_font_size(field.font_size);
            builder.push_style(&run);
            builder.add_text(value.model.display_name(value.lang));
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
        layout.draw(
            canvas,
            &field,
            &cached.paragraph,
            props.state,
            props.enabled,
            props.focused,
        );
        Ok(())
    }
}
