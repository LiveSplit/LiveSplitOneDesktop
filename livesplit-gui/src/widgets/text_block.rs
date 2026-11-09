//! Text-block layout, paragraph painting and rendering alignment conversion.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.

pub use crate::style_model::{TextBlockAlign, TextBlockStyle};
use crate::{
    AccessibilityBuilder, FontContext,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    graphics::{Canvas, Color, Point, Rect, text::TextAlign},
    widgets::{
        Event, Measure, Update, Widget,
        text::{build_paragraph, build_paragraph_aligned, measure_text},
    },
};
use accesskit::{Live, Node, NodeId, Role};
use unicode_segmentation::UnicodeSegmentation;

impl TextBlockAlign {
    const fn to_text_align(self) -> TextAlign {
        match self {
            Self::Start => TextAlign::Left,
            Self::Center => TextAlign::Center,
        }
    }
}

pub struct TextBlock {
    text: String,
    style: TextBlockStyle,
    rect: Rect,
    live: Option<Live>,
}

impl TextBlock {
    pub fn new(text: impl Into<String>, style: TextBlockStyle) -> Self {
        Self {
            text: text.into(),
            style,
            rect: Rect::new_empty(),
            live: None,
        }
    }

    /// Announce a changing status without moving keyboard focus. Callers choose
    /// the live-region priority and still supply all visible/localized text.
    pub fn with_live_region(mut self, live: Live) -> Self {
        self.live = Some(live);
        self
    }
}

impl<Message> Widget<Message> for TextBlock {
    fn handle_event(&mut self, _event: Event<'_>) -> Update<Message> {
        Update::none()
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

        if let Some(live) = self.live {
            node.set_live(live);
        }

        if let Some(level) = level {
            node.set_level(level);
        }

        nodes.push(builder.push_node(path, node, vec![text_run_id]));
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        Ok(measure_text_block(
            fonts,
            &self.style,
            &self.text,
            available_width,
        ))
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        draw_text_block(canvas, fonts, &self.style, &self.text, self.rect);
        Ok(())
    }
}

pub fn measure_text_block(
    fonts: &FontContext,
    style: &TextBlockStyle,
    text: &str,
    max_width: f32,
) -> Measure {
    if style.wrap {
        measure_text(
            fonts,
            text,
            style.font_size,
            style.font_families,
            max_width,
            style.italic_hint,
            style.bold_hint,
        )
    } else {
        let paragraph = build_paragraph(
            fonts,
            text,
            style.font_size,
            style.font_families,
            Color::WHITE,
            100_000.0,
            style.italic_hint,
            style.bold_hint,
        );

        Measure {
            width: paragraph.longest_line().ceil() + 1.0,
            height: paragraph.height(),
        }
    }
}

pub fn draw_text_block(
    canvas: &Canvas,
    fonts: &FontContext,
    style: &TextBlockStyle,
    text: &str,
    rect: Rect,
) {
    if text.is_empty() {
        return;
    }

    let paragraph = build_paragraph_aligned(
        fonts,
        text,
        style.font_size,
        style.font_families,
        style.color,
        if style.wrap { rect.width() } else { 100_000.0 },
        style.italic_hint,
        style.bold_hint,
        style.align.to_text_align(),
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
