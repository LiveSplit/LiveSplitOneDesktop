//! Rich paragraph shaping and image placeholders. All work here is retained by
//! the caller's width/font cache; unchanged painting never rebuilds paragraphs.

use crate::{
    FontContext,
    graphics::{
        Image, Rect,
        text::{
            FontStyle, Paragraph, ParagraphBuilder, ParagraphStyle, PlaceholderAlignment,
            PlaceholderStyle, RectHeightStyle, RectWidthStyle, TextBaseline, TextDecoration,
            TextStyle,
        },
    },
    text::{
        accessible::Font,
        markdown::{Block, Content, Kind, Span},
    },
    widgets::{
        MarkdownImages, MarkdownStyle,
        content::{
            markdown::hints::{Anchor, Hint},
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
        Some((
            marker,
            Rect::from_xywh(
                -gap - width,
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
    links: &[Anchor],
    hints: &[Hint],
) -> Shape {
    let size = font_size(block, style);

    let mut base = TextStyle::new();
    base.set_font_size(size)
        .set_font_families(style.body.font_families)
        .set_color(style.body.color);
    let mut paragraph_style = ParagraphStyle::new();
    paragraph_style.set_text_style(&base);
    let mut builder = ParagraphBuilder::new(&paragraph_style, fonts.collection());
    let mut pictures = Vec::new();
    let mut text_offset = 0;

    if block.spans.is_empty() && block.marker.is_some() {
        // An empty list item still needs one line of height for its marker.
        builder.add_text("\u{200b}");
    }

    for span in &block.spans {
        let mut text_style = base.clone();
        let font = span_font(block, span, style);
        text_style.set_font_style(match (font.bold, font.italic) {
            (true, true) => FontStyle::bold_italic(),
            (true, false) => FontStyle::bold(),
            (false, true) => FontStyle::italic(),
            (false, false) => FontStyle::normal(),
        });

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
                    false,
                    false,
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
                    alternative,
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

    // Shape the marker once with the block, outside its wrapping text box.
    let marker = block.marker.as_ref().map(|marker| {
        build_paragraph(
            fonts,
            marker,
            size,
            style.body.font_families,
            style.body.color,
            style.list_indent.max(width),
            false,
            false,
        )
    });

    Shape {
        paragraph,
        pictures,
        links,
        link_text,
        hints,
        marker,
    }
}
