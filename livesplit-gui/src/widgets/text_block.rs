use accesskit::{Node, NodeId, Role};
use skia_safe::{Canvas, Color, FontMgr, Point, Rect, textlayout::TextAlign};
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    AccessibilityBuilder,
    accessibility::{is_accessible_rect, rect_to_accesskit},
};

use super::{
    Widget, WidgetMeasure, WidgetUpdate,
    text::{build_paragraph, build_paragraph_aligned, measure_text},
};

#[derive(Clone, Copy, Default)]
pub enum TextBlockAlign {
    #[default]
    Start,
    Center,
}

impl TextBlockAlign {
    const fn to_skia(self) -> TextAlign {
        match self {
            Self::Start => TextAlign::Left,
            Self::Center => TextAlign::Center,
        }
    }
}

#[derive(Clone)]
pub struct TextBlockStyle {
    pub font_size: f32,
    pub font_families: &'static [&'static str],
    pub color: Color,
    pub italic_hint: bool,
    pub bold_hint: bool,
    pub wrap: bool,
    pub align: TextBlockAlign,
}

impl Default for TextBlockStyle {
    fn default() -> Self {
        crate::theme::body_text_style()
    }
}

pub struct TextBlockWidget {
    text: String,
    style: TextBlockStyle,
    rect: Rect,
}

impl TextBlockWidget {
    pub fn new(text: impl Into<String>, style: TextBlockStyle) -> Self {
        Self {
            text: text.into(),
            style,
            rect: Rect::new_empty(),
        }
    }
}

impl<Message> Widget<Message> for TextBlockWidget {
    fn handle_event(&mut self, _event: super::WidgetEvent<'_>) -> WidgetUpdate<Message> {
        WidgetUpdate::none()
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if self.text.is_empty() || !is_accessible_rect(self.rect) {
            return;
        }

        let (role, level) = accessibility_role_for_style(&self.style);
        let mut text_run = Node::new(Role::TextRun);
        text_run.set_value(self.text.as_str());
        text_run.set_bounds(rect_to_accesskit(self.rect));
        text_run.set_character_lengths(character_lengths(&self.text));

        path.push(0);
        let text_run_id = builder.push_node(path, text_run, Vec::new());
        path.pop();

        let mut node = Node::new(role);
        node.set_bounds(rect_to_accesskit(self.rect));
        node.set_label(self.text.as_str());
        if let Some(level) = level {
            node.set_level(level);
        }
        nodes.push(builder.push_node(path, node, vec![text_run_id]));
    }

    fn measure(
        &mut self,
        font_manager: &FontMgr,
        available_width: f32,
    ) -> crate::GuiResult<WidgetMeasure> {
        Ok(measure_text_block(
            font_manager,
            &self.style,
            &self.text,
            available_width,
        ))
    }

    fn layout(&mut self, _font_manager: &FontMgr, rect: Rect) -> crate::GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        draw_text_block(canvas, font_manager, &self.style, &self.text, self.rect);
        Ok(())
    }
}

pub fn measure_text_block(
    font_manager: &FontMgr,
    style: &TextBlockStyle,
    text: &str,
    max_width: f32,
) -> WidgetMeasure {
    if style.wrap {
        measure_text(
            font_manager,
            text,
            style.font_size,
            style.font_families,
            max_width,
            style.italic_hint,
            style.bold_hint,
        )
    } else {
        let paragraph = build_paragraph(
            font_manager,
            text,
            style.font_size,
            style.font_families,
            Color::WHITE,
            100_000.0,
            style.italic_hint,
            style.bold_hint,
        );
        WidgetMeasure {
            width: paragraph.longest_line().ceil() + 1.0,
            height: paragraph.height(),
        }
    }
}

pub fn draw_text_block(
    canvas: &Canvas,
    font_manager: &FontMgr,
    style: &TextBlockStyle,
    text: &str,
    rect: Rect,
) {
    if text.is_empty() {
        return;
    }

    let paragraph = build_paragraph_aligned(
        font_manager,
        text,
        style.font_size,
        style.font_families,
        style.color,
        if style.wrap { rect.width() } else { 100_000.0 },
        style.italic_hint,
        style.bold_hint,
        style.align.to_skia(),
    );
    paragraph.paint(canvas, Point::new(rect.left, rect.top));
}

fn accessibility_role_for_style(style: &TextBlockStyle) -> (Role, Option<usize>) {
    if style.font_size >= 24.0 {
        (Role::Heading, Some(1))
    } else {
        (Role::Paragraph, None)
    }
}

fn character_lengths(text: &str) -> Vec<u8> {
    text.graphemes(true)
        .map(|grapheme| grapheme.len().min(u8::MAX as usize) as u8)
        .collect()
}
