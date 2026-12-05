//! Immutable Markdown documents, independent of windows, drawing and networking.
//!
//! Parsing preserves authored text and raw HTML as text. Callers resolve relative
//! web URLs against the document's origin, supply image data separately and own
//! link activation. No document can execute HTML or initiate a download.

mod parse;
pub(crate) mod selection;
#[cfg(test)]
mod tests;

use crate::{graphics::text::TextDirection, text::paragraph::horizontal::automatic_direction};
use url::Url;

/// Formatting carried by one inline span, including nested emphasis.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Format {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
    pub link_title: Option<String>,
}

/// Images retain alternative text for fallback and accessibility; an optional
/// title supplies hover help. Site adapters identify emotes with `inline`, while
/// the viewer preserves their natural image dimensions and aspect ratio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Text(String),
    Image {
        source: String,
        alt: String,
        title: Option<String>,
        inline: bool,
    },
}

impl Content {
    /// Length in shaped text and native attributed storage. An image occupies
    /// one object-replacement character regardless of its alternative text.
    pub(crate) fn utf16_len(&self) -> usize {
        match self {
            Self::Text(value) => value.encode_utf16().count(),
            Self::Image { .. } => 1,
        }
    }
}

/// Authored inline content with independent formatting and optional link action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub content: Content,
    pub format: Format,
}

/// Structural presentation. Table coordinates are zero-based within each table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Paragraph,
    Heading(u8),
    Code,
    Rule,
    TableCell {
        row: usize,
        column: usize,
        columns: usize,
        header: bool,
    },
}

/// A paragraph or table cell. Indentation and quote depth are structural, not
/// spaces embedded in the content, so narrow layouts can still wrap correctly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    /// Inset the whole block within the surrounding document. All cells in a
    /// row share its section depth. This layout grouping adds no list items
    /// to copied text or HTML.
    pub section_depth: usize,
    /// List nesting within the authored Markdown.
    pub indent: usize,
    pub quote_depth: usize,
    /// A list marker belongs outside the body, including for image-only items.
    pub marker: Option<String>,
    pub spans: Vec<Span>,
}

impl Block {
    /// One Markdown block corresponds to one HTML element with dir=auto.
    /// Line wrapping, explicit line breaks, list markers and image alt labels
    /// do not start a new direction context within that element.
    pub(crate) fn direction(&self) -> TextDirection {
        automatic_direction(
            self.spans
                .iter()
                .filter_map(|span| match &span.content {
                    Content::Text(text) => Some(text.as_str()),
                    Content::Image { .. } => None,
                })
                .flat_map(str::chars),
        )
    }
}

/// An editable projection of parsed content. Site adapters may add plain-text
/// headings or emote images before sharing the document with a viewer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    pub blocks: Vec<Block>,
}

/// How to display a single source newline within a Markdown paragraph.
/// Explicit hard breaks and literal code blocks keep their newlines in both modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoftBreaks {
    /// Preserve author-entered line breaks, as in speedrun.com rules.
    Newline,
    /// Let the viewer wrap prose to its available width.
    Space,
}

impl Document {
    /// Parse CommonMark with tables, task lists and strikethrough. Soft line
    /// breaks remain visible, matching the web editor's safe Markdown renderer.
    pub fn parse(source: &str) -> Self {
        Self::parse_with_soft_breaks(source, SoftBreaks::Newline)
    }

    /// Parse the same Markdown extensions with the caller's soft-break policy.
    pub fn parse_with_soft_breaks(source: &str, soft_breaks: SoftBreaks) -> Self {
        parse::document(source, soft_breaks)
    }

    /// Resolve document-relative references without accepting executable or local
    /// file schemes. This is always a web origin, never a filesystem directory.
    /// Invalid targets keep their visible text/alternative text; the viewer only
    /// accepts decoded image snapshots and has no filesystem/network capability.
    pub fn resolve_urls(&mut self, base: &str) {
        let base = Url::parse(base).ok().filter(is_web_url);

        for block in &mut self.blocks {
            for span in &mut block.spans {
                if let Some(link) = span.format.link.take() {
                    span.format.link = web_url(&link, base.as_ref());
                }

                if let Content::Image { source, .. } = &mut span.content {
                    *source = web_url(source, base.as_ref()).unwrap_or_default();
                }
            }
        }
    }

    /// Enumerate resolved image references in display order, including repeats.
    /// Download services choose their own deduplication and resource limits.
    pub fn images(&self) -> impl Iterator<Item = &str> {
        self.blocks
            .iter()
            .flat_map(|block| &block.spans)
            .filter_map(|span| match &span.content {
                Content::Image { source, .. } if !source.is_empty() => Some(source.as_str()),
                _ => None,
            })
    }
}

fn web_url(value: &str, base: Option<&Url>) -> Option<String> {
    parse_web_url(value, base).map(Into::into)
}

pub(crate) fn parse_web_url(value: &str, base: Option<&Url>) -> Option<Url> {
    // WHATWG URL parsing treats backslashes as slashes for web origins. Reject
    // them before joining so Windows/UNC/device paths cannot become downloads
    // from a different host. Root-relative web paths still use forward slashes.
    if value.contains('\\') {
        return None;
    }

    let url = Url::parse(value)
        .ok()
        .or_else(|| base.and_then(|base| base.join(value).ok()))?;
    is_web_url(&url).then_some(url)
}

/// Only resolved, public web URLs may become active links or clipboard links.
pub(crate) fn web_target(value: &str) -> bool {
    parse_web_url(value, None).is_some()
}

fn is_web_url(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
}
