//! CommonMark event projection into the renderer-independent document model.
//! This owns structure and formatting, never URL policy, assets or site emotes.

use crate::text::markdown::{Block, Content, Document, Format, Kind, SoftBreaks, Span};
use linkify::{LinkFinder, LinkKind};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

#[derive(Default)]
struct Builder {
    document: Document,
    block: Block,
    format: Format,
    formats: Vec<Format>,
    lists: Vec<Option<u64>>,
    marker: Option<String>,
    quote_depth: usize,
    images: Vec<PendingImage>,
    table: Option<(usize, usize, usize, bool)>,
}

struct PendingImage {
    source: String,
    alt: String,
    title: Option<String>,
}

impl Builder {
    fn flush(&mut self) {
        // Even an empty heading/code block ends its structural kind. Tight list
        // items may have no Paragraph start event to reset it for us afterward.
        let block = std::mem::take(&mut self.block);

        if !block.spans.is_empty()
            || block.marker.is_some()
            || matches!(block.kind, Kind::Rule | Kind::TableCell { .. })
        {
            self.document.blocks.push(block);
        }

        self.block.indent = self.lists.len();
        self.block.quote_depth = self.quote_depth;
    }

    fn begin_content(&mut self) {
        if self.block.spans.is_empty() {
            self.block.indent = self.lists.len();
            self.block.quote_depth = self.quote_depth;
            self.block.marker = self.marker.take();
        }
    }

    fn text(&mut self, text: &str) {
        if let Some(image) = self.images.last_mut() {
            image.alt.push_str(text);
            return;
        }

        self.begin_content();

        let mut format = self.format.clone();
        format.code |= self.block.kind == Kind::Code;

        if let Some(Span {
            content: Content::Text(previous),
            format: previous_format,
        }) = self.block.spans.last_mut()
            && *previous_format == format
        {
            previous.push_str(text);
        } else {
            self.block.spans.push(Span {
                content: Content::Text(text.into()),
                format,
            });
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph | Tag::Heading { .. } | Tag::CodeBlock(_) => {
                self.flush();

                self.block.kind = match tag {
                    Tag::Heading { level, .. } => Kind::Heading(level as u8),
                    Tag::CodeBlock(_) => Kind::Code,
                    _ => Kind::Paragraph,
                };
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.quote_depth += 1;
                self.block.quote_depth = self.quote_depth;
            }
            Tag::List(start) => {
                if self.marker.is_some() {
                    self.begin_content();
                }

                self.flush();
                self.lists.push(start);
            }
            Tag::Item => {
                self.flush();
                self.marker = Some(match self.lists.last_mut() {
                    Some(Some(number)) => {
                        let marker = format!("{number}.");
                        *number += 1;
                        marker
                    }
                    _ => "•".into(),
                });
            }
            Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. } => {
                self.formats.push(self.format.clone());

                match tag {
                    Tag::Emphasis => self.format.italic = true,
                    Tag::Strong => self.format.bold = true,
                    Tag::Strikethrough => self.format.strike = true,
                    Tag::Link {
                        dest_url, title, ..
                    } => {
                        self.format.link = Some(dest_url.into_string());
                        self.format.link_title = (!title.is_empty()).then(|| title.into_string());
                    }
                    _ => {}
                }
            }
            Tag::Image {
                dest_url, title, ..
            } => {
                self.images.push(PendingImage {
                    source: dest_url.into_string(),
                    alt: String::new(),
                    title: (!title.is_empty()).then(|| title.into_string()),
                });
            }
            Tag::Table(alignments) => {
                self.flush();
                self.table = Some((0, 0, alignments.len(), true));
            }
            Tag::TableRow => {
                if let Some((row, column, _, header)) = &mut self.table {
                    *row += 1;
                    *column = 0;
                    *header = false;
                }
            }
            Tag::TableCell => {
                self.flush();

                if let Some((row, column, columns, header)) = self.table {
                    self.block.kind = Kind::TableCell {
                        row,
                        column,
                        columns,
                        header,
                    };

                    self.format.bold = header;
                }
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock => self.flush(),
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.quote_depth = self.quote_depth.saturating_sub(1);
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Item => {
                if self.marker.is_some() {
                    self.begin_content();
                }

                self.flush();
                self.marker = None;
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
                if let Some(format) = self.formats.pop() {
                    self.format = format;
                }
            }
            TagEnd::Image => {
                if let Some(image) = self.images.pop() {
                    // Nested image syntax contributes alternative text to the
                    // outer image, rather than leaking a second visible image.
                    if let Some(parent) = self.images.last_mut() {
                        parent.alt.push_str(&image.alt);
                        return;
                    }

                    self.begin_content();
                    self.block.spans.push(Span {
                        content: Content::Image {
                            source: image.source,
                            alt: image.alt,
                            title: image.title,
                            inline: false,
                        },
                        format: self.format.clone(),
                    });
                }
            }
            TagEnd::TableCell => {
                self.flush();
                self.format.bold = false;

                if let Some((_, column, _, _)) = &mut self.table {
                    *column += 1;
                }
            }
            TagEnd::Table => {
                self.flush();
                self.table = None;
            }
            _ => {}
        }
    }
}

pub fn document(source: &str, soft_breaks: SoftBreaks) -> Document {
    let mut builder = Builder::default();
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;

    for event in Parser::new_ext(source, options) {
        match event {
            Event::Start(tag) => builder.start(tag),
            Event::End(tag) => builder.end(tag),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => builder.text(&text),
            Event::Code(text) => {
                let previous = builder.format.code;
                builder.format.code = true;
                builder.text(&text);
                builder.format.code = previous;
            }
            Event::SoftBreak => builder.text(match soft_breaks {
                SoftBreaks::Newline => "\n",
                SoftBreaks::Space => " ",
            }),
            Event::HardBreak => builder.text("\n"),
            Event::Rule => {
                builder.flush();
                builder.begin_content();
                builder.block.kind = Kind::Rule;
                builder.flush();
            }
            Event::TaskListMarker(checked) => builder.text(if checked { "☑ " } else { "☐ " }),
            Event::FootnoteReference(text) | Event::InlineMath(text) | Event::DisplayMath(text) => {
                builder.text(&text)
            }
        }
    }

    builder.flush();

    let mut document = builder.document;
    linkify(&mut document);

    document
}

fn linkify(document: &mut Document) {
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url]).url_must_have_scheme(false);

    for block in &mut document.blocks {
        let spans = std::mem::take(&mut block.spans);

        for span in spans {
            let Content::Text(text) = &span.content else {
                block.spans.push(span);
                continue;
            };

            if span.format.code || span.format.link.is_some() {
                block.spans.push(span);
                continue;
            }

            for piece in finder.spans(text) {
                let mut format = span.format.clone();

                if piece.kind() == Some(&LinkKind::Url) {
                    let target = piece.as_str();
                    format.link = Some(if target.contains("://") {
                        target.into()
                    } else {
                        format!("https://{target}")
                    });
                }

                block.spans.push(Span {
                    content: Content::Text(piece.as_str().into()),
                    format,
                });
            }
        }
    }
}
