//! Safe HTML and plain-text fragments for a selected document range.
//! Only renderer-owned structural tags are emitted; authored HTML is escaped and
//! image/link destinations are checked again. Export performs no asset fetching.

use crate::text::markdown::{
    Block, Content, Document, Format, Kind, is_web_url,
    selection::{Index, OBJECT, Selection, containers::Containers},
};
use std::ops::Range;
use url::Url;

pub(crate) struct Fragment {
    pub plain: String,
    pub html: String,
}

fn escape(output: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            _ => output.push(character),
        }
    }
}

fn web_target(value: &str) -> bool {
    !value.contains('\\') && Url::parse(value).is_ok_and(|url| is_web_url(&url))
}

fn formatted(
    output: &mut String,
    format: &Format,
    content: impl FnOnce(&mut String),
    code_block: bool,
) {
    let link = format.link.as_deref().filter(|target| web_target(target));

    if let Some(link) = link {
        output.push_str("<a href=\"");
        escape(output, link);
        output.push('"');

        if let Some(title) = &format.link_title {
            output.push_str(" title=\"");
            escape(output, title);
            output.push('"');
        }

        output.push('>');
    }

    let tags = [
        (format.bold, "strong"),
        (format.italic, "em"),
        (format.strike, "del"),
        (format.code && !code_block, "code"),
    ];

    for (enabled, tag) in tags {
        if enabled {
            output.push('<');
            output.push_str(tag);
            output.push('>');
        }
    }

    content(output);

    for (enabled, tag) in tags.into_iter().rev() {
        if enabled {
            output.push_str("</");
            output.push_str(tag);
            output.push('>');
        }
    }

    if link.is_some() {
        output.push_str("</a>");
    }
}

fn spans(block: &Block, range: Range<usize>, result: &mut Fragment) {
    let mut offset = 0;

    for span in &block.spans {
        let length = match &span.content {
            Content::Text(text) => text.len(),
            Content::Image { .. } => OBJECT.len(),
        };

        let start = range.start.max(offset);
        let end = range.end.min(offset + length);

        if start < end {
            match &span.content {
                Content::Text(text) => {
                    let text = &text[start - offset..end - offset];
                    result.plain.push_str(text);

                    formatted(
                        &mut result.html,
                        &span.format,
                        |output| {
                            for (index, line) in text.split('\n').enumerate() {
                                if index > 0 {
                                    output.push_str(if block.kind == Kind::Code {
                                        "\n"
                                    } else {
                                        "<br>"
                                    });
                                }

                                escape(output, line);
                            }
                        },
                        block.kind == Kind::Code,
                    );
                }
                Content::Image {
                    source, alt, title, ..
                } => {
                    result.plain.push_str(alt);

                    formatted(
                        &mut result.html,
                        &span.format,
                        |output| {
                            if web_target(source) {
                                output.push_str("<img src=\"");
                                escape(output, source);
                                output.push_str("\" alt=\"");
                                escape(output, alt);
                                output.push('"');

                                if let Some(title) = title {
                                    output.push_str(" title=\"");
                                    escape(output, title);
                                    output.push('"');
                                }

                                output.push('>');
                            } else {
                                escape(output, alt);
                            }
                        },
                        false,
                    );
                }
            }
        }

        offset += length;
    }
}

pub fn fragment(document: &Document, index: &Index, selection: Selection) -> Fragment {
    let mut result = Fragment {
        plain: String::new(),
        html: String::new(),
    };

    if selection.is_empty() {
        return result;
    }

    let (start, end) = selection.ordered();
    let mut containers = Containers::default();
    let mut previous: Option<&Block> = None;

    for block_index in start.block..=end.block.min(document.blocks.len().saturating_sub(1)) {
        let Some(block) = document.blocks.get(block_index) else {
            continue;
        };
        let range = selection.range_in(block_index, index.body(block_index).len());

        // An endpoint at a nonempty block's start selects none of that block.
        // Preserve empty structure crossed by the passage. A final empty block's
        // start is also Index::end(), so a multi-block selection reaching that
        // position includes its structure, as Select All must.
        let selected_empty_structure = index.body(block_index).is_empty()
            && (block_index < end.block || (start.block < end.block && end == index.end()))
            && (block.kind == Kind::Rule || block.marker.is_some());

        if range.is_empty() && !selected_empty_structure {
            continue;
        }

        if let Some(previous) = previous {
            let separator = match (previous.kind, block.kind) {
                (Kind::TableCell { row: previous, .. }, Kind::TableCell { row, .. })
                    if previous == row =>
                {
                    "\t"
                }

                (Kind::TableCell { .. }, Kind::TableCell { .. }) => "\n",
                _ if previous.indent > 0 && block.indent > 0 => "\n",
                _ => "\n\n",
            };

            result.plain.push_str(separator);
        }

        containers.before(&mut result.html, block, previous);

        if range.start == 0
            && let Some(marker) = &block.marker
        {
            result.plain.push_str(marker);
            result.plain.push(' ');
        }

        let tag = match block.kind {
            Kind::Heading(1) => "h1",
            Kind::Heading(2) => "h2",
            Kind::Heading(3) => "h3",
            Kind::Heading(4) => "h4",
            Kind::Heading(5) => "h5",
            Kind::Heading(_) => "h6",
            Kind::Code => "pre",
            Kind::TableCell { header: true, .. } => "th",
            Kind::TableCell { .. } => "td",
            _ => "p",
        };

        if block.kind == Kind::Rule {
            result.html.push_str("<hr>");
            result.plain.push_str("---");
        } else {
            result.html.push('<');
            result.html.push_str(tag);
            result.html.push('>');

            if block.kind == Kind::Code {
                result.html.push_str("<code>");
            }

            spans(block, range, &mut result);

            if block.kind == Kind::Code {
                result.html.push_str("</code>");
            }

            result.html.push_str("</");
            result.html.push_str(tag);
            result.html.push('>');
        }

        previous = Some(block);
    }

    containers.finish(&mut result.html);
    result
}
