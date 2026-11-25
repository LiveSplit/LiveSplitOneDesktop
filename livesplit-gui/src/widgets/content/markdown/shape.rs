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
    text::markdown::{Block, Content, Kind},
    widgets::{
        MarkdownImages, MarkdownStyle,
        content::{
            markdown::hints::{Anchor, Hint},
            typography::build_paragraph,
        },
    },
};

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
    pub underlines: Vec<Vec<Rect>>,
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

// Logical pixels, matching ordinary Link's crisp hover decoration.
const UNDERLINE_THICKNESS: f32 = 1.0;

pub fn shape(
    fonts: &FontContext,
    block: &Block,
    images: &MarkdownImages,
    style: &MarkdownStyle,
    width: f32,
    links: &[Anchor],
    hints: &[Hint],
) -> Shape {
    let size = match block.kind {
        Kind::Heading(level) => {
            style.heading_sizes
                [usize::from(level.saturating_sub(1)).min(style.heading_sizes.len() - 1)]
        }
        _ => style.body.font_size,
    };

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
        let bold = span.format.bold || matches!(block.kind, Kind::Heading(_));
        text_style.set_font_style(match (bold, span.format.italic) {
            (true, true) => FontStyle::bold_italic(),
            (true, false) => FontStyle::bold(),
            (false, true) => FontStyle::italic(),
            (false, false) => FontStyle::normal(),
        });

        if span.format.code {
            text_style.set_font_families(style.code_families);
        }

        let mut decoration = TextDecoration::NO_DECORATION;

        if span.format.link.is_some() {
            text_style.set_color(style.link.colors.text);
        }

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

    let underlines = links
        .iter()
        .map(|anchor| {
            anchor
                .text_ranges
                .iter()
                .flat_map(|range| {
                    paragraph
                        .get_rects_for_range(
                            range.clone(),
                            RectHeightStyle::Tight,
                            RectWidthStyle::Tight,
                        )
                        .into_iter()
                        .map(|text_box| {
                            // A one-logical-pixel decoration matches ordinary Link.
                            // Round the edge to keep it crisp at integer UI scales.
                            Rect::from_xywh(
                                text_box.rect.left.round(),
                                (text_box.rect.bottom - UNDERLINE_THICKNESS).round(),
                                text_box.rect.width().round(),
                                UNDERLINE_THICKNESS,
                            )
                        })
                })
                .collect()
        })
        .collect();
    let links = links
        .iter()
        .map(|anchor| {
            paragraph
                .get_rects_for_range(
                    anchor.range.clone(),
                    RectHeightStyle::Tight,
                    RectWidthStyle::Tight,
                )
                .into_iter()
                .map(|text_box| text_box.rect)
                .collect()
        })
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
        underlines,
        hints,
        marker,
    }
}
