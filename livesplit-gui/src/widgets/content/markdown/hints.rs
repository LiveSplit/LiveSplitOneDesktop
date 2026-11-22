//! Authored labels, link actions and hover help in paragraph UTF-16 coordinates.
//! This projection owns no popup or geometry. Image help takes precedence over
//! its enclosing link so a linked image retains its title and destination. Alt
//! text remains fallback/accessibility content, never an implicit hover title.

use crate::text::markdown::{Block, Content};
use std::ops::Range;

pub struct Anchor {
    pub target: String,
    pub label: String,
    pub range: Range<usize>,
    pub text_ranges: Vec<Range<usize>>,
    title: Option<String>,
}

pub struct Hint {
    pub text: String,
    pub range: Range<usize>,
    pub image: Option<usize>,
}

pub struct Interactions {
    pub text: String,
    pub anchors: Vec<Anchor>,
    pub hints: Vec<Hint>,
}

fn help(parts: &[Option<&str>]) -> String {
    let mut result = String::new();

    for (index, part) in parts.iter().enumerate() {
        if let Some(part) = part.filter(|part| !part.is_empty())
            && !parts[..index].contains(&Some(part))
        {
            if !result.is_empty() {
                result.push('\n');
            }

            result.push_str(part);
        }
    }

    result
}

pub fn project(block: &Block) -> Interactions {
    let mut result = Interactions {
        text: String::new(),
        anchors: Vec::new(),
        hints: Vec::new(),
    };

    let mut offset = 0;
    let mut image_index = 0;

    if let Some(marker) = &block.marker {
        result.text.push_str(marker);
        result.text.push(' ');
    }

    for span in &block.spans {
        let (label, length) = match &span.content {
            Content::Text(value) => (value.as_str(), value.encode_utf16().count()),
            Content::Image { alt, title, .. } => {
                let text = help(&[
                    title.as_deref(),
                    span.format.link_title.as_deref(),
                    span.format.link.as_deref(),
                ]);

                if !text.is_empty() {
                    result.hints.push(Hint {
                        text,
                        range: offset..offset + 1,
                        image: Some(image_index),
                    });
                }

                image_index += 1;
                (alt.as_str(), 1)
            }
        };

        result.text.push_str(label);

        if let Some(target) = &span.format.link {
            if let Some(previous) = result.anchors.last_mut()
                && previous.target == *target
                && previous.title == span.format.link_title
                && previous.range.end == offset
            {
                previous.label.push_str(label);
                previous.range.end += length;

                if matches!(span.content, Content::Text(_)) {
                    previous.text_ranges.push(offset..offset + length);
                }
            } else {
                let mut text_ranges = Vec::new();

                if matches!(span.content, Content::Text(_)) {
                    text_ranges.push(offset..offset + length);
                }

                result.anchors.push(Anchor {
                    target: target.clone(),
                    label: label.into(),
                    range: offset..offset + length,
                    text_ranges,
                    title: span.format.link_title.clone(),
                });
            }
        }

        offset += length;
    }

    // Insert link hints first: reverse hit testing below gives the image's
    // more specific help priority without allocating during pointer movement.
    let mut links = Vec::new();

    for anchor in &result.anchors {
        let text = help(&[
            anchor.title.as_deref(),
            (anchor.label != anchor.target).then_some(anchor.target.as_str()),
        ]);

        if !text.is_empty() {
            links.push(Hint {
                text,
                range: anchor.range.clone(),
                image: None,
            });
        }
    }

    links.append(&mut result.hints);
    result.hints = links;
    result
}

#[cfg(test)]
mod tests {
    use crate::{text::markdown::Document, widgets::content::markdown::hints::*};

    #[test]
    fn image_help_uses_titles_and_link_destination_without_promoting_alt_text() {
        let document = Document::parse(
            "[![alt](image \"image title\")](https://example.org/ \"link title\") ![alt only](missing) ![](empty)",
        );
        let projected = project(&document.blocks[0]);
        let image_help: Vec<_> = projected
            .hints
            .iter()
            .filter(|hint| hint.image.is_some())
            .collect();
        assert_eq!(image_help.len(), 1);

        assert_eq!(
            image_help[0].text,
            "image title\nlink title\nhttps://example.org/"
        );

        assert_eq!(image_help[0].range, 0..1);
    }

    #[test]
    fn labeled_links_group_formatting_and_use_utf16_ranges_without_redundant_url_help() {
        let document = Document::parse(
            "🏁 [a **bold** label](https://example.org/) [https://example.org/](https://example.org/)",
        );
        let projected = project(&document.blocks[0]);
        assert_eq!(projected.anchors.len(), 2);
        assert_eq!(projected.anchors[0].label, "a bold label");
        assert_eq!(projected.anchors[0].range, 3..15);
        assert_eq!(projected.hints.len(), 1);
        assert_eq!(projected.hints[0].text, "https://example.org/");
    }
}
