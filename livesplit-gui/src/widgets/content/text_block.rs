//! Text-block layout, paragraph painting and rendering alignment conversion.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.

pub use crate::appearance::styles::{TextBlockAlign, TextBlockStyle};
use crate::{
    AccessibilityBuilder, FontContext,
    accessibility::{is_accessible_rect, rect_to_accesskit, text_node},
    graphics::{
        Canvas, Color, Point, Rect,
        text::{LayoutFonts, Paragraph, TextAlign},
    },
    text::accessible::{self, Font, Run},
    widgets::{
        Event, Measure, Update, Widget,
        content::typography::{
            build_paragraph, build_paragraph_aligned, font_style, intrinsic_size, make_text_style,
            measure_text, single_line,
        },
    },
};
use accesskit::{Action, ActionRequest, Live, NodeId};
use std::{cell::OnceCell, num::NonZeroUsize};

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

pub struct TextBlock {
    text: String,
    style: TextBlockStyle,
    rect: Rect,
    live: Option<Live>,
    ellipsized: bool,
    heading: Option<NonZeroUsize>,
    // Geometry belongs to the paragraph, so moving a caption leaves both
    // caches valid. Layout and paint share the same shaped paragraph.
    shape: Option<(LayoutFonts, f32, Paragraph)>,
    runs: OnceCell<Vec<Run>>,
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
            ellipsized: false,
            heading: None,
            shape: None,
            runs: OnceCell::new(),
            measures: Vec::new(),
            measure_fonts: None,
        }
    }

    /// Fit a single line into a bounded column. The full authored caption
    /// stays available to accessibility, even when only a prefix is painted.
    pub fn ellipsize(mut self) -> Self {
        self.ellipsized = true;
        self.shape = None;
        self.runs.take();
        self.measures.clear();
        self
    }

    fn bounded_line(&self, fonts: &FontContext, width: f32) -> Paragraph {
        let style = &self.style;
        let mut run = make_text_style(style.font_size, style.font_families, style.color);
        run.set_font_style(font_style(style.italic_hint, style.bold_hint));
        single_line(
            fonts,
            &self.text,
            &run,
            Some(width),
            Some(style.align.to_text_align()),
        )
    }

    fn prepare(&mut self, fonts: &FontContext, rect: Rect) {
        self.rect = rect;
        if !self.text.is_empty()
            && !self
                .shape
                .as_ref()
                .is_some_and(|(cached, width, _)| cached.matches(fonts) && *width == rect.width())
        {
            self.shape = Some((
                LayoutFonts::new(fonts),
                rect.width(),
                if self.ellipsized {
                    self.bounded_line(fonts, rect.width())
                } else {
                    shape_text_block(fonts, &self.style, &self.text, rect.width())
                },
            ));
            self.runs.take();
        }
    }

    /// A visible form caption. Its text supplies the accessible name of
    /// controls associated with it, including when a layout wraps the label.
    pub fn label(text: impl Into<String>, style: TextBlockStyle) -> Self {
        Self::new(text, style)
    }

    /// Announce a changing status without moving keyboard focus. Callers choose
    /// the live-region priority and still supply all visible/localized text.
    pub fn with_live_region(mut self, live: Live) -> Self {
        self.live = Some(live);
        self
    }

    /// Include this text in heading navigation at the given one-based level.
    /// Ordinary text stays static text, regardless of the font chosen for display.
    pub fn with_heading_level(mut self, level: NonZeroUsize) -> Self {
        self.heading = Some(level);
        self
    }
}

impl<Message> Widget<Message> for TextBlock {
    fn handle_event(&mut self, _event: Event<'_>) -> Update<Message> {
        Update::none()
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        if let (Action::ScrollIntoView, [i]) = (request.action, path)
            && let Some(run) = self.runs.get().and_then(|runs| runs.get(*i))
        {
            return Update::reveal(run.bounds_at(Point::new(self.rect.left, self.rect.top)));
        }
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

        let Some((fonts, _, paragraph)) = &self.shape else {
            return;
        };
        let origin = Point::new(self.rect.left, self.rect.top);
        let runs = self
            .runs
            .get_or_init(|| accessible::caption_runs(&self.text, paragraph));
        let children = builder.push_caption(path, runs, origin, self.rect);

        let mut node = text_node(&self.text, self.heading);
        Font {
            families: self.style.font_families,
            size: self.style.font_size,
            foreground: self.style.color,
            bold: self.style.bold_hint,
            italic: self.style.italic_hint,
        }
        .apply(&mut node);
        node.set_language(fonts.fonts().locale().as_ref());
        node.set_text_align(match self.style.align {
            TextBlockAlign::Start => accesskit::TextAlign::Left,
            TextBlockAlign::Center => accesskit::TextAlign::Center,
        });
        node.set_bounds(rect_to_accesskit(self.rect));

        if let Some(live) = self.live {
            node.set_live(live);
        }

        nodes.push(builder.push_node(path, node, children));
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

        let measure = if self.ellipsized {
            // Probing other widths must leave the laid-out paragraph and its
            // accessibility runs intact. These measurements have their own cache.
            let mut size = intrinsic_size(&self.bounded_line(fonts, available_width));
            size.width = size.width.min(available_width.max(0.0));
            size
        } else {
            measure_text_block(fonts, &self.style, &self.text, available_width)
        };

        if self.measures.len() == MEASURE_CACHE_WIDTHS {
            self.measures.remove(0);
        }

        self.measures.push((available_width, measure));
        Ok(measure)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        self.prepare(fonts, rect);
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        self.prepare(fonts, self.rect);
        if let Some((_, _, paragraph)) = &self.shape {
            let saved = self.ellipsized.then(|| {
                let saved = canvas.save();
                canvas.clip_rect(self.rect, true);
                saved
            });
            paragraph.paint(canvas, Point::new(self.rect.left, self.rect.top));
            if let Some(saved) = saved {
                canvas.restore_to_count(saved);
            }
        }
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

    shape_text_block(fonts, style, text, rect.width())
        .paint(canvas, Point::new(rect.left, rect.top));
}

fn shape_text_block(
    fonts: &FontContext,
    style: &TextBlockStyle,
    text: &str,
    width: f32,
) -> Paragraph {
    build_paragraph_aligned(
        fonts,
        text,
        style.font_size,
        style.font_families,
        style.color,
        if style.wrap { width } else { 100_000.0 },
        style.italic_hint,
        style.bold_hint,
        style.align.to_text_align(),
    )
}

#[cfg(test)]
mod tests {
    use crate::{
        appearance::theme::{Appearance, TextScale},
        graphics::{surfaces, text::FontMgr},
        widgets::content::text_block::*,
    };
    use accesskit::Role;

    #[test]
    fn text_scale_enlarges_logical_type_before_the_display_scales_its_ink() {
        let fonts = FontContext::new(FontMgr::new());
        // A single line isolates glyph height from wrapping. Compare actual
        // ink so applying either scale twice (or omitting one) fails the test.
        let ink_height = |factor, dpi| {
            let appearance = Appearance::Dark.with_text_scale(TextScale::new(factor).unwrap());
            let mut surface = surfaces::raster_n32_premul((320, 160)).unwrap();
            let canvas = surface.canvas();
            canvas.clear(Color::TRANSPARENT);
            canvas.scale((dpi, dpi));
            draw_text_block(
                canvas,
                &fonts,
                &appearance.body_text_style(),
                "Hg",
                Rect::from_wh(150.0, 75.0),
            );
            let pixels = surface.peek_pixels().unwrap();
            pixels
                .bytes()
                .unwrap()
                .as_chunks::<{ 320 * 4 }>()
                .0
                .iter()
                .filter(|row| row.iter().any(|&byte| byte != 0))
                .count() as f32
        };

        let normal = ink_height(1.0, 1.0);
        assert!(normal > 0.0);
        for dpi in [1.0, 1.5, 2.0] {
            for factor in [1.0, 2.0] {
                // Hinting and antialiased boundary pixels round at each
                // physical size. Normalize before allowing two logical pixels.
                let normalized = ink_height(factor, dpi) / dpi / factor as f32;
                assert!(
                    (normalized - normal).abs() <= 2.0,
                    "{factor} at {dpi}x DPI: {normalized}, expected {normal}"
                );
            }
        }
    }

    #[test]
    fn heading_navigation_is_independent_of_text_size() {
        let fonts = FontContext::new(FontMgr::new());
        let bounds = Rect::from_wh(240.0, 60.0);
        let text = "fixture.Überschrift";
        let small_heading = TextBlock::new(text, Appearance::Dark.body_text_style())
            .with_heading_level(NonZeroUsize::new(2).unwrap());
        let large_text = TextBlock::new(text, Appearance::Dark.heading_text_style(30.0));

        for (mut block, role, level) in [
            (small_heading, Role::Heading, Some(2)),
            (large_text, Role::Label, None),
        ] {
            block = block.with_live_region(Live::Polite);
            Widget::<()>::layout(&mut block, &fonts, bounds).unwrap();
            let mut builder = AccessibilityBuilder::new("fixture", bounds);
            let mut nodes = Vec::new();
            Widget::<()>::append_accessibility(&block, &mut builder, &mut Vec::new(), &mut nodes);
            let tree = builder.finish(nodes).into_parts().0;
            let (_, node) = tree.nodes.iter().find(|(_, n)| n.role() == role).unwrap();
            if role == Role::Heading {
                assert_eq!(node.label(), Some(text));
            } else {
                assert_eq!(node.value(), Some(text));
                assert_eq!(node.label(), None);
            }
            assert_eq!(node.level(), level);
            assert_eq!(node.live(), Some(Live::Polite));

            let value: String = node
                .children()
                .iter()
                .map(|id| {
                    let (_, run) = tree.nodes.iter().find(|(rid, _)| id == rid).unwrap();
                    assert_eq!(run.role(), Role::TextRun);
                    run.value().unwrap()
                })
                .collect();
            assert_eq!(value, text);
        }
    }

    #[test]
    fn bounded_captions_keep_the_full_accessible_text_on_one_painted_line() {
        let fonts = FontContext::new(FontMgr::new());
        let appearance = Appearance::Dark.with_text_scale(TextScale::new(2.25).unwrap());
        let style = TextBlockStyle {
            align: TextBlockAlign::Center,
            wrap: true,
            ..appearance.body_text_style()
        };
        let bounds = Rect::from_xywh(10.0, 5.0, 160.0, 100.0);
        for text in ["A", "A long comparison name\nwith another line"] {
            let mut block = TextBlock::new(text, style.clone()).ellipsize();
            Widget::<()>::layout(&mut block, &fonts, bounds).unwrap();
            // A parent can probe another width between layout and accessibility.
            // Retain the shape and character positions of the allocated rectangle.
            Widget::<()>::measure(&mut block, &fonts, 24.0).unwrap();
            let mut builder = AccessibilityBuilder::new("fixture", bounds);
            let mut roots = Vec::new();
            Widget::<()>::append_accessibility(&block, &mut builder, &mut vec![0], &mut roots);
            let (tree, _) = builder.finish(roots).into_parts();
            let runs: Vec<_> = tree
                .nodes
                .iter()
                .map(|(_, node)| node)
                .filter(|node| node.role() == Role::TextRun)
                .collect();
            let value: String = runs.iter().map(|run| run.value().unwrap()).collect();
            assert_eq!(value, text);
            let first = runs[0].bounds().unwrap();
            assert!(first.height() > 0.0);
            if text == "A" {
                assert!(first.x0 > f64::from(bounds.left + bounds.width() * 0.25));
            }
            for run in runs {
                let rect = run.bounds().unwrap();
                assert!(rect.height() == 0.0 || rect.y0 == first.y0);
            }
        }
    }

    #[test]
    fn word_geometry_follows_the_painted_line_through_a_scrolling_viewport() {
        let fonts = FontContext::new(FontMgr::new());
        let viewport = Rect::from_wh(240.0, 60.0);
        let mut block = TextBlock::new("one two", Appearance::Dark.body_text_style());
        for top in [100.0, 10.0] {
            let allocation = Rect::from_xywh(5.0, top, 180.0, 36.0);
            Widget::<()>::layout(&mut block, &fonts, allocation).unwrap();
            let mut builder = AccessibilityBuilder::new("fixture", viewport);
            let mut nodes = Vec::new();
            Widget::<()>::append_accessibility(&block, &mut builder, &mut vec![0], &mut nodes);
            let (tree, paths) = builder.finish(nodes).into_parts();
            let (id, run) = tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::TextRun)
                .unwrap();
            assert_eq!(run.word_starts(), &[0, 4]);
            let rect = run.bounds().unwrap();
            let expected = top < viewport.bottom;
            assert_eq!(rect.height() > 0.0, expected);

            let positions = run.character_positions().unwrap();
            assert!(positions[4] > positions[0]);
            let request = ActionRequest {
                target_tree: accesskit::TreeId::ROOT,
                target_node: *id,
                action: Action::ScrollIntoView,
                data: None,
            };
            let update =
                Widget::<()>::handle_accessibility_action(&mut block, &paths[id][1..], &request);
            let Some(crate::widgets::ScrollRequest::ByAndReveal { rect, .. }) =
                update.scroll_request
            else {
                panic!("a reading cursor can reveal an offscreen line without moving focus");
            };
            assert!(rect.top >= top && rect.height() > 0.0);
            assert!(!Widget::<()>::has_focus(&block));
        }
    }

    #[test]
    fn line_breaks_retain_the_caret_geometry_of_blank_and_trailing_lines() {
        let fonts = FontContext::new(FontMgr::new());
        let mut style = Appearance::Dark.body_text_style();
        style.wrap = true;
        let mut block = TextBlock::new("x\n\ny\n", style);
        let bounds = Rect::from_xywh(12.0, 18.0, 180.0, 200.0);
        Widget::<()>::layout(&mut block, &fonts, bounds).unwrap();
        let mut builder = AccessibilityBuilder::new("fixture", bounds);
        let mut roots = Vec::new();
        Widget::<()>::append_accessibility(&block, &mut builder, &mut vec![0], &mut roots);
        let (tree, _) = builder.finish(roots).into_parts();
        let runs: Vec<_> = tree
            .nodes
            .iter()
            .map(|(_, n)| n)
            .filter(|n| n.role() == Role::TextRun)
            .collect();
        let lines: Vec<_> = runs.iter().map(|r| r.value().unwrap()).collect();
        assert_eq!(lines, ["x\n", "\n", "y\n", ""]);
        let boxes: Vec<_> = runs.iter().map(|r| r.bounds().unwrap()).collect();
        assert!(boxes.iter().all(|b| b.height() > 0.0 && b.x0 >= 12.0));
        assert!(boxes.windows(2).all(|p| p[0].y0 < p[1].y0));
        assert_eq!(boxes[1].width(), 0.0);
        assert_eq!(boxes[3].width(), 0.0);
        assert!(runs[0].character_positions().unwrap()[1] > 0.0);
        assert_eq!(runs[0].character_widths().unwrap()[1], 0.0);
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
