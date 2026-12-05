//! Publishes Markdown in reading order. Links retain their widget action
//! paths. Text-run positions belong to the document selection, including
//! spaces between links and the placeholders for inline images.

use crate::{
    AccessibilityBuilder,
    accessibility::{RunLine, is_accessible_rect, rect_to_accesskit, text_node},
    graphics::{
        Point, Rect,
        text::{RectHeightStyle, RectWidthStyle},
    },
    text::{
        accessible::{self, Run},
        markdown::{Content, Kind, Span, selection::OBJECT},
    },
    widgets::content::markdown::{paragraph::ParagraphView, shape},
};
use accesskit::{Node, NodeId, Role, TextDecoration, TextDecorationStyle};
use std::num::NonZeroUsize;

fn span_text(span: &Span) -> &str {
    match &span.content {
        Content::Text(value) => value.as_str(),
        Content::Image { .. } => OBJECT,
    }
}

impl<T> ParagraphView<T> {
    /// One set of paragraph-local boxes per shape. The screen origin is applied
    /// on publication so scrolling cannot trigger a new hit test per character.
    fn accessible_runs(&self) -> &[Vec<Run>] {
        let Some(cache) = &self.cache else { return &[] };
        cache.accessible_runs.get_or_init(|| {
            let block = &self.document.blocks[self.index];
            let text: String = block.spans.iter().map(span_text).collect();
            let lengths = block.spans.iter().map(span_text);
            let paragraph = &cache.shape.paragraph;
            let glyphs = accessible::measure(&text, lengths, Some(paragraph));
            let bounds = Rect::from_wh(
                paragraph.max_width().max(paragraph.longest_line()),
                paragraph.height(),
            );
            let mut inlines: Vec<Vec<Run>> = (0..self.interactions.inlines.len())
                .map(|_| Vec::new())
                .collect();
            let mut inline = 0;
            let mut byte = 0;
            let mut start = 0;
            for span in &block.spans {
                let end = byte + span_text(span).len();
                if end == byte {
                    continue;
                }
                while inline + 1 < inlines.len()
                    && byte >= self.interactions.inlines[inline].body.end
                {
                    inline += 1;
                }
                let stop = if end == text.len() {
                    glyphs.len()
                } else {
                    start + glyphs[start..].partition_point(|g| g.byte < end)
                };
                let font = shape::span_font(block, span, &self.style);
                let mut pieces = accessible::runs(
                    &text,
                    &glyphs[start..stop],
                    Some((Point::new(0.0, 0.0), bounds)),
                );
                for run in &mut pieces {
                    font.apply(&mut run.node);
                    run.node.set_language(cache.fonts.fonts().locale().as_ref());
                    run.node.set_text_align(accessible::start_alignment(
                        paragraph.direction_at_line(run.line),
                    ));
                    if matches!(block.kind, Kind::Code | Kind::TableCell { .. }) {
                        run.node
                            .set_background_color(accessible::color(self.style.code_background));
                    }
                    if span.format.strike {
                        run.node.set_strikethrough(TextDecoration {
                            style: TextDecorationStyle::Solid,
                            color: accessible::color(font.foreground),
                        });
                    }
                }
                inlines[inline].extend(pieces);
                start = stop;
                byte = end;
            }
            // Blank cells need a range endpoint as well.
            if text.is_empty() {
                inlines[0] = accessible::runs("", &glyphs, Some((Point::default(), bounds)));
            }
            inlines
        })
    }

    /// Run paths share their link's prefix so activation still routes to
    /// the link widget. Reading a line needs its unclipped paragraph box.
    pub(crate) fn run_bounds(&self, path: &[usize]) -> Option<Rect> {
        let (inline, byte) = match *path {
            [prefix, index, byte] if prefix == self.children.len() => (index, byte),
            [link, byte] => (
                self.interactions
                    .inlines
                    .iter()
                    .position(|inline| inline.link == Some(link))?,
                byte,
            ),
            _ => return None,
        };
        let runs = self.accessible_runs().get(inline)?;
        let run = &runs[runs
            .binary_search_by_key(&byte, |run| run.bytes.start)
            .ok()?];
        let insets = self.insets();
        Some(run.bounds_at(Point::new(
            self.rect.left + insets.left,
            self.rect.top + insets.top,
        )))
    }

    pub(crate) fn publish_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if let Some(selection) = &self.selection {
            selection.layout.borrow_mut().text_runs.clear();
        }
        if !is_accessible_rect(self.rect) {
            return;
        }

        let kind = self.document.blocks[self.index].kind;
        let heading = match kind {
            Kind::Heading(level) => NonZeroUsize::new(usize::from(level)),
            _ => None,
        };
        let content = &self.interactions;
        let mut children = Vec::new();
        let mut line = RunLine::default();
        let insets = self.insets();
        let origin = Point::new(self.rect.left + insets.left, self.rect.top + insets.top);
        let runs = self.accessible_runs();
        for (index, inline) in content.inlines.iter().enumerate() {
            // Only actual link paths are routed to child widgets. Text and
            // structural nodes live under a suffix beyond the final link.
            if let Some(link) = inline.link {
                path.push(link);
            } else {
                path.extend([self.children.len(), index]);
            }

            let bounds = self.inline_bounds(index);
            let mut ids = Vec::new();
            for run in runs.get(index).into_iter().flatten() {
                let node = run.placed(origin);
                // A queued selection can outlive reflow. A new line at the
                // same ordinal must never reinterpret the old character index.
                path.push(run.bytes.start);
                let id = builder.push_inline_run(path, node, run.line, &mut line);
                path.pop();
                if let Some(selection) = &self.selection {
                    selection.register_run(id, run.bytes.clone());
                }
                ids.push(id);
            }

            let label = &content.text[inline.label.clone()];
            if let Some(link) = inline.link {
                let before = children.len();
                builder.with_primary_node(
                    &mut children,
                    |builder, children| {
                        self.children[link].append_accessibility(builder, path, children)
                    },
                    |node| {
                        for &id in &ids {
                            node.push_child(id);
                        }
                    },
                );
                // A zero-area link has no actionable element but its bytes
                // still belong to the selectable document.
                if before == children.len() {
                    children.extend(ids);
                }
            } else if kind == Kind::Rule
                || label.is_empty()
                || (heading.is_some() && content.inlines.len() == 1)
            {
                children.extend(ids);
            } else {
                let mut node = text_node(label, None);
                node.set_bounds(rect_to_accesskit(bounds));
                children.push(builder.push_node(path, node, ids));
            }

            path.pop();
            if inline.link.is_none() {
                path.pop();
            }
        }

        let mut block = if heading.is_some() {
            text_node(&content.text, heading)
        } else if kind == Kind::Rule {
            Node::new(Role::Splitter)
        } else if content.inlines.len() > 1 {
            // The paragraph groups actual text and links. Giving it the whole
            // sentence as a name would make a reader announce those words twice.
            Node::new(Role::Paragraph)
        } else {
            nodes.extend(children);
            self.append_break(builder, path, nodes, &line);
            return;
        };
        block.set_bounds(rect_to_accesskit(self.rect));
        path.push(self.children.len());
        nodes.push(builder.push_node(path, block, children));
        path.pop();
        self.append_break(builder, path, nodes, &line);
    }

    fn append_break(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
        line: &RunLine,
    ) {
        let Some(next) = self.document.blocks.get(self.index + 1) else {
            return;
        };
        let Some(selection) = &self.selection else {
            return;
        };
        let block = &self.document.blocks[self.index];
        let value = match (block.kind, next.kind) {
            (Kind::TableCell { row: a, .. }, Kind::TableCell { row: b, .. }) if a == b => "\t",
            _ => "\n",
        };
        let node = builder.separator_after(value, line);
        // Link indices and structural labels occupy the earlier path suffixes.
        path.push(self.children.len() + 1);
        let id = builder.push_node(path, node, Vec::new());
        path.pop();
        nodes.push(id);
        selection.register_separator(id, selection.index.body(self.index).len());
    }

    fn inline_bounds(&self, index: usize) -> Rect {
        if self.interactions.inlines.len() == 1 {
            return self.rect;
        }
        let Some(cache) = &self.cache else {
            return self.rect;
        };
        let bounds = cache.accessible_bounds.get_or_init(|| {
            let shape = &cache.shape;
            self.interactions
                .inlines
                .iter()
                .map(|inline| {
                    let mut bounds = Rect::new_empty();
                    if let Some(link) = inline.link {
                        for fragment in &shape.links[link] {
                            bounds.join(*fragment);
                        }
                    } else {
                        for fragment in shape.paragraph.get_rects_for_range(
                            inline.shaped.clone(),
                            RectHeightStyle::Tight,
                            RectWidthStyle::Tight,
                        ) {
                            bounds.join(fragment.rect);
                        }
                        if inline.label.start == 0
                            && let Some((_, marker)) =
                                shape.positioned_marker(self.style.marker_gap)
                        {
                            bounds.join(marker);
                        }
                    }
                    bounds
                })
                .collect()
        });
        let insets = self.insets();
        bounds[index].with_offset(Point::new(
            self.rect.left + insets.left,
            self.rect.top + insets.top,
        ))
    }
}
