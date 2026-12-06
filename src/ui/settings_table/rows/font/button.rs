//! The full-width font value shown in a settings row. The ordinary button
//! owns input and opens the chooser. Its face and accessible value both read
//! the retained setting, including changes made while the popup is open.

use crate::{layout::fonts as layout_fonts, ui::settings_table::bindings::font::FontBinding};
use livesplit_core::{Lang, rendering::FontKind};
use livesplit_gui::{
    FontContext, GuiResult,
    graphics::{Canvas, Color, text::LayoutFonts},
    theme::Appearance,
    widgets::{ButtonData, ButtonProps, DropdownLabel, DropdownLayout},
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
    label: DropdownLabel,
    fonts: LayoutFonts,
    selection: Option<[Option<usize>; 4]>,
    color: Color,
    size: f32,
}

impl Face {
    pub fn draw(
        &mut self,
        value: &FontValue,
        canvas: &Canvas,
        fonts: &FontContext,
        appearance: Appearance,
        props: ButtonProps<'_>,
    ) -> GuiResult<Option<Rc<str>>> {
        let field = appearance.dropdown_style();
        let color = field.colors.text;
        let layout = DropdownLayout::new(props.rect, &field);
        let selection = value.model.selection_key();
        if self.cached.as_ref().is_some_and(|c| {
            c.selection != selection
                || c.color != color
                || c.size != field.font_size
                || !c.fonts.matches(fonts)
        }) {
            self.cached = None;
        }
        let cached = self.cached.get_or_insert_with(|| {
            let font = value.model.selected_font();
            let mut run = layout_fonts::text_style(font.as_ref(), FontKind::Text);
            run.set_color(color).set_font_size(field.font_size);
            let label = DropdownLabel::styled(fonts, &value.model.display_name(value.lang), &run);
            LabelLayout {
                label,
                fonts: LayoutFonts::new(fonts),
                selection,
                color,
                size: field.font_size,
            }
        });
        Ok(layout.draw(
            canvas,
            &field,
            &cached.label,
            props.state,
            props.enabled,
            props.focused,
        ))
    }
}
