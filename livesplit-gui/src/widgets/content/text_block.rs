//! Text-block layout, paragraph painting and rendering alignment conversion.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.

pub use crate::appearance::styles::{TextBlockAlign, TextBlockStyle};
use crate::{
    AccessibilityBuilder, FontContext,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    graphics::{
        Canvas, Color, Point, Rect,
        text::{LayoutFonts, TextAlign},
    },
    text::boundaries::graphemes,
    widgets::{
        Event, Measure, Update, Widget,
        content::typography::{build_paragraph, build_paragraph_aligned, measure_text},
    },
};
use accesskit::{Live, Node, NodeId, Role};
use std::num::NonZeroUsize;

impl TextBlockAlign {
    const fn to_text_align(self) -> TextAlign {
        match self {
            Self::Start => TextAlign::Left,
            Self::Center => TextAlign::Center,
        }
    }
}

/// How many measurement widths a text block remembers. Parents ask for a
/// block's size at a few widths per frame (min-content, max-content and the
/// final width of flex rows and columns), so one entry would be replaced
/// before it was asked for again.
const MEASURE_CACHE_WIDTHS: usize = 4;

enum TextPurpose {
    Paragraph,
    Label,
    Heading(NonZeroUsize),
}

pub struct TextBlock {
    text: String,
    style: TextBlockStyle,
    rect: Rect,
    live: Option<Live>,
    purpose: TextPurpose,
    /// Measurements by available width, most recently used last. Layout caches
    /// revalidate by remeasuring every child on each frame, which for a long
    /// settings list meant shaping thousands of paragraphs per scrolled frame.
    /// Text and style never change after construction, so a measurement only
    /// depends on the width and the font resources it was shaped with.
    measures: Vec<(f32, Measure)>,
    measure_fonts: Option<LayoutFonts>,
}

impl TextBlock {
    pub fn new(text: impl Into<String>, style: TextBlockStyle) -> Self {
        Self {
            text: text.into(),
            style,
            rect: Rect::new_empty(),
            live: None,
            purpose: TextPurpose::Paragraph,
            measures: Vec::new(),
            measure_fonts: None,
        }
    }

    /// A visible form caption. Its text supplies the accessible name of
    /// controls associated with it, including when a layout wraps the label.
    pub fn label(text: impl Into<String>, style: TextBlockStyle) -> Self {
        Self {
            purpose: TextPurpose::Label,
            ..Self::new(text, style)
        }
    }

    /// Announce a changing status without moving keyboard focus. Callers choose
    /// the live-region priority and still supply all visible/localized text.
    pub fn with_live_region(mut self, live: Live) -> Self {
        self.live = Some(live);
        self
    }

    /// Include this text in heading navigation at the given one-based level.
    /// The default is a paragraph, regardless of the font chosen for display.
    pub fn with_heading_level(mut self, level: NonZeroUsize) -> Self {
        self.purpose = TextPurpose::Heading(level);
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

        let mut text_run = Node::new(Role::TextRun);
        text_run.set_value(self.text.as_str());
        text_run.set_bounds(rect_to_accesskit(self.rect));
        text_run.set_character_lengths(character_lengths(&self.text));

        path.push(0);
        let text_run_id = builder.push_node(path, text_run, Vec::new());
        path.pop();

        let role = match self.purpose {
            TextPurpose::Paragraph => Role::Paragraph,
            TextPurpose::Label => Role::Label,
            TextPurpose::Heading(_) => Role::Heading,
        };
        let mut node = Node::new(role);
        node.set_bounds(rect_to_accesskit(self.rect));
        if role == Role::Label {
            // AccessKit obtains the native name of static text from its value.
            node.set_value(self.text.as_str());
        } else {
            node.set_label(self.text.as_str());
        }
        if let TextPurpose::Heading(level) = self.purpose {
            node.set_level(level.get());
        }

        if let Some(live) = self.live {
            node.set_live(live);
        }

        nodes.push(builder.push_node(path, node, vec![text_run_id]));
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        if !self
            .measure_fonts
            .as_ref()
            .is_some_and(|cached| cached.matches(fonts))
        {
            self.measures.clear();
            self.measure_fonts = Some(LayoutFonts::new(fonts));
        }

        if let Some(index) = self
            .measures
            .iter()
            .position(|(width, _)| width.to_bits() == available_width.to_bits())
        {
            let entry = self.measures.remove(index);
            self.measures.push(entry);
            return Ok(entry.1);
        }

        let measure = measure_text_block(fonts, &self.style, &self.text, available_width);

        if self.measures.len() == MEASURE_CACHE_WIDTHS {
            self.measures.remove(0);
        }

        self.measures.push((available_width, measure));
        Ok(measure)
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

fn character_lengths(text: &str) -> Vec<u8> {
    graphemes(text)
        .map(|grapheme| grapheme.len().min(u8::MAX as usize) as u8)
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::{
        appearance::theme::Appearance, graphics::text::FontMgr, widgets::content::text_block::*,
    };

    #[test]
    fn heading_navigation_is_independent_of_text_size() {
        let fonts = FontContext::new(FontMgr::new());
        let bounds = Rect::from_wh(240.0, 60.0);
        let text = "fixture.Überschrift";
        let small_heading = TextBlock::new(text, Appearance::Dark.body_text_style())
            .with_heading_level(NonZeroUsize::new(2).unwrap());
        let large_paragraph = TextBlock::new(text, Appearance::Dark.heading_text_style(30.0));

        for (mut block, role, level) in [
            (small_heading, Role::Heading, Some(2)),
            (large_paragraph, Role::Paragraph, None),
        ] {
            block = block.with_live_region(Live::Polite);
            Widget::<()>::layout(&mut block, &fonts, bounds).unwrap();
            let mut builder = AccessibilityBuilder::new("fixture", bounds);
            let mut nodes = Vec::new();
            Widget::<()>::append_accessibility(&block, &mut builder, &mut Vec::new(), &mut nodes);
            let tree = builder.finish(nodes).into_parts().0;
            let (_, node) = tree.nodes.iter().find(|(_, n)| n.role() == role).unwrap();
            assert_eq!(node.label(), Some(text));
            assert_eq!(node.level(), level);
            assert_eq!(node.live(), Some(Live::Polite));

            let [run_id] = node.children() else {
                panic!("both roles expose their text as one readable run");
            };
            let (_, run) = tree.nodes.iter().find(|(id, _)| id == run_id).unwrap();
            assert_eq!(run.role(), Role::TextRun);
            assert_eq!(run.value(), Some(text));
        }
    }

    #[test]
    fn cached_measurements_match_fresh_ones_across_widths_and_fonts() {
        let style = TextBlockStyle {
            wrap: true,
            ..Appearance::Dark.body_text_style()
        };
        let text = "Split on checkpoint 3 of chapter 7, then again on the next one";
        let mut block = TextBlock::new(text, style.clone());
        let fonts = FontContext::new(FontMgr::new());
        let other_fonts = FontContext::new(FontMgr::new());

        // More widths than the cache holds, revisited out of order, so hits,
        // misses and evictions all occur.
        for (fonts, width) in [
            (&fonts, 400.0),
            (&fonts, 120.0),
            (&fonts, 400.0),
            (&fonts, 60.0),
            (&fonts, 30.0),
            (&fonts, 90.0),
            (&fonts, 400.0),
            (&other_fonts, 120.0),
            (&fonts, 120.0),
        ] {
            let cached = Widget::<()>::measure(&mut block, fonts, width).unwrap();
            let fresh = measure_text_block(fonts, &style, text, width);
            assert_eq!(
                (cached.width, cached.height),
                (fresh.width, fresh.height),
                "{width}"
            );
        }
    }
}
