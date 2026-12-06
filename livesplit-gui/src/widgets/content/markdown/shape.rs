//! Rich paragraph shaping and image placeholders. All work here is retained by
//! the caller's width/font cache; unchanged painting never rebuilds paragraphs.

use crate::{
    FontContext,
    graphics::{
        Image, Rect,
        text::{
            FontStyle, ParagraphStyle, PlaceholderAlignment, PlaceholderStyle, RectHeightStyle,
            RectWidthStyle, TextAlign, TextBaseline, TextDecoration, TextDirection, TextStyle,
        },
    },
    text::{
        accessible::Font,
        markdown::{Block, Content, Kind, Span},
        paragraph::{Paragraph, ParagraphBuilder},
    },
    widgets::{
        Insets, MarkdownImages, MarkdownStyle,
        content::{
            markdown::{hints::Interactions, paragraph_insets},
            typography::build_paragraph,
        },
        controls::link::visible_link_fragments,
    },
};
use std::cell::LazyCell;

pub struct Picture {
    pub text_offset: usize,
    pub rect: Rect,
    pub image: Option<Image>,
    pub alternative: Paragraph,
}

pub struct Shape {
    pub insets: Insets,
    pub paragraph: Paragraph,
    pub pictures: Vec<Picture>,
    pub links: Vec<Vec<Rect>>,
    pub link_text: Vec<Vec<Rect>>,
    pub hints: Vec<Vec<Rect>>,
    pub marker: Option<Paragraph>,
}

impl Shape {
    /// The list marker sits outside the line-wrapping body and shares its
    /// first baseline. Paint and accessibility both use this local rectangle.
    pub(crate) fn positioned_marker(&self, gap: f32) -> Option<(&Paragraph, Rect)> {
        let marker = self.marker.as_ref()?;
        let width = marker.longest_line();
        let x = match self.paragraph.direction_at_line(0) {
            TextDirection::LTR => -gap - width,
            TextDirection::RTL => self.paragraph.max_width() + gap,
        };
        Some((
            marker,
            Rect::from_xywh(
                x,
                self.paragraph.alphabetic_baseline() - marker.alphabetic_baseline(),
                width,
                marker.height(),
            ),
        ))
    }
}

fn font_size(block: &Block, style: &MarkdownStyle) -> f32 {
    match block.kind {
        Kind::Heading(level) => {
            style.heading_sizes
                [usize::from(level.saturating_sub(1)).min(style.heading_sizes.len() - 1)]
        }
        _ => style.body.font_size,
    }
}

/// The same authored span controls both painting and the attributes exposed
/// for its accessible range, including code fonts embedded inside a link.
pub(crate) fn span_font(block: &Block, span: &Span, style: &MarkdownStyle) -> Font {
    Font {
        families: if span.format.code {
            style.code_families
        } else {
            style.body.font_families
        },
        size: font_size(block, style),
        foreground: if span.format.link.is_some() {
            style.link.colors.text
        } else {
            style.body.color
        },
        bold: span.format.bold || matches!(block.kind, Kind::Heading(_)),
        italic: span.format.italic,
    }
}

pub fn shape(
    fonts: &FontContext,
    block: &Block,
    images: &MarkdownImages,
    style: &MarkdownStyle,
    width: f32,
    interactions: &Interactions,
    direction: TextDirection,
) -> Shape {
    let Interactions {
        anchors: links,
        hints,
        ..
    } = interactions;
    let size = font_size(block, style);

    // Shape the marker once with the block, outside its wrapping text box.
    let marker = block.marker.as_ref().map(|marker| {
        build_paragraph(
            fonts,
            marker,
            size,
            style.body.font_families,
            style.body.color,
            f32::INFINITY,
            FontStyle::normal(),
        )
    });
    let mut insets = paragraph_insets(block, style, direction);
    if let Some(marker) = &marker {
        // Keep the usual column unless a wide number would be clipped at the
        // block edge. The first and wrapped lines must still share a column.
        let leading = match direction {
            TextDirection::LTR => &mut insets.left,
            TextDirection::RTL => &mut insets.right,
        };
        *leading = leading.max(marker.longest_line() + style.marker_gap);
    }
    let width = (width - insets.left - insets.right).max(1.0);

    let mut base = TextStyle::new();
    base.set_font_size(size)
        .set_font_families(style.body.font_families)
        .set_color(style.body.color);
    let mut paragraph_style = ParagraphStyle::new();
    paragraph_style.set_text_style(&base);
    // Align the native layout itself so painting, selection, links, and
    // accessibility all see the same x coordinates after wrapping.
    paragraph_style.set_text_direction(direction);
    paragraph_style.set_text_align(TextAlign::Start);
    let mut builder = if block.spans.iter().any(|span| {
        matches!(&span.content, Content::Text(value) if ParagraphBuilder::needs_projection(value))
    }) {
        // The layout needs the complete logical text to resolve Unicode
        // paragraph separators across style spans and inline images.
        let mut source = String::new();
        for span in &block.spans {
            match &span.content {
                Content::Text(text) => source.push_str(text),
                Content::Image { .. } => source.push('\u{fffc}'),
            }
        }
        ParagraphBuilder::directed(
            &paragraph_style,
            fonts.collection(),
            &source,
            Some(direction),
            TextAlign::Start,
        )
    } else {
        ParagraphBuilder::uniform(&paragraph_style, fonts.collection(), direction)
    };
    let mut pictures = Vec::new();
    let mut text_offset = 0;

    if block.spans.is_empty() && block.marker.is_some() {
        // An empty list item still needs one line of height for its marker.
        builder.add_text("\u{200b}");
    }

    for span in &block.spans {
        let mut text_style = base.clone();
        let font = span_font(block, span, style);
        text_style.set_font_style(FontStyle::from_emphasis(font.bold, font.italic));

        text_style.set_font_families(font.families);

        let mut decoration = TextDecoration::NO_DECORATION;

        text_style.set_color(font.foreground);

        if span.format.strike {
            decoration |= TextDecoration::LINE_THROUGH;
        }

        text_style.set_decoration_type(decoration);
        builder.push_style(&text_style);

        match &span.content {
            Content::Text(text) => {
                builder.add_text(text);
                text_offset += text.len();
            }
            Content::Image { source, alt, .. } => {
                let alternative = build_paragraph(
                    fonts,
                    alt,
                    size,
                    style.body.font_families,
                    style.body.color,
                    width,
                    FontStyle::normal(),
                );

                let image = images.get(source).cloned();
                let (picture_width, picture_height) = if let Some(image) = &image {
                    // The web renderer uses the emote's natural 1x dimensions.
                    // Capping it at the text font size shrinks a 28px emote to
                    // half size. All images keep their intrinsic dimensions,
                    // subject to the caller's width and page-height limits.
                    let height = style.image_max_height;
                    let scale = (width / image.width().max(1) as f32)
                        .min(height / image.height().max(1) as f32)
                        .min(1.0);
                    (image.width() as f32 * scale, image.height() as f32 * scale)
                } else {
                    (
                        alternative.longest_line().max(size).min(width),
                        alternative.height().max(size),
                    )
                };

                builder.add_placeholder(&PlaceholderStyle::new(
                    picture_width,
                    picture_height,
                    PlaceholderAlignment::Middle,
                    TextBaseline::Alphabetic,
                    0.0,
                ));
                pictures.push(Picture {
                    text_offset,
                    rect: Rect::new_empty(),
                    image,
                    alternative: alternative.into(),
                });
                text_offset += crate::text::markdown::selection::OBJECT.len();
            }
        }

        builder.pop();
    }

    let mut paragraph = builder.build();
    paragraph.layout(width.max(1.0));

    for (picture, text_box) in pictures
        .iter_mut()
        .zip(paragraph.get_rects_for_placeholders())
    {
        picture.rect = text_box.rect;
    }

    // Share the line metrics across every link in this paragraph. Plain
    // paragraphs and links containing only images need no underline geometry.
    let lines = LazyCell::new(|| paragraph.get_line_metrics());
    let link_text = links
        .iter()
        .map(|anchor| {
            anchor
                .text_ranges
                .iter()
                .flat_map(|range| visible_link_fragments(&paragraph, &lines, range.clone()))
                .collect()
        })
        .collect();
    let links = links
        .iter()
        .map(|anchor| visible_link_fragments(&paragraph, &lines, anchor.range.clone()).collect())
        .collect();
    let hints = hints
        .iter()
        .map(|hint| {
            if let Some(index) = hint.image {
                pictures
                    .get(index)
                    .map(|picture| vec![picture.rect])
                    .unwrap_or_default()
            } else {
                paragraph
                    .get_rects_for_range(
                        hint.range.clone(),
                        RectHeightStyle::Tight,
                        RectWidthStyle::Tight,
                    )
                    .into_iter()
                    .map(|text_box| text_box.rect)
                    .collect()
            }
        })
        .collect();

    Shape {
        insets,
        paragraph,
        pictures,
        links,
        link_text,
        hints,
        marker: marker.map(Into::into),
    }
}
