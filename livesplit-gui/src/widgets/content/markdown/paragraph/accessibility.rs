//! Publishes Markdown in reading order. Links retain their widget action
//! paths. Text-run positions belong to the document selection, including
//! spaces between links and the placeholders for inline images.

use crate::{
    AccessibilityBuilder,
    accessibility::{is_accessible_rect, rect_to_accesskit, text_node},
    graphics::{
        Point, Rect,
        text::{RectHeightStyle, RectWidthStyle},
    },
    text::markdown::Kind,
    widgets::content::markdown::paragraph::ParagraphView,
};
use accesskit::{Node, NodeId, Role};
use std::num::NonZeroUsize;

impl<T> ParagraphView<T> {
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
        for (index, inline) in content.inlines.iter().enumerate() {
            // Only actual link paths are routed to child widgets. Text and
            // structural nodes live under a suffix beyond the final link.
            if let Some(link) = inline.link {
                path.push(link);
            } else {
                path.extend([self.children.len(), index]);
            }

            let bounds = self.inline_bounds(index);
            path.push(0);
            let run = self.selection.as_ref().map(|selection| {
                selection.publish_run(self.index, inline.body.clone(), bounds, builder, path)
            });
            path.pop();

            let label = &content.text[inline.label.clone()];
            if let Some(link) = inline.link {
                let before = children.len();
                builder.with_primary_node(
                    &mut children,
                    |builder, children| {
                        self.children[link].append_accessibility(builder, path, children)
                    },
                    |node| {
                        if let Some(id) = run {
                            node.push_child(id);
                        }
                    },
                );
                // A zero-area link has no actionable element but its bytes
                // still belong to the selectable document.
                if before == children.len() {
                    children.extend(run);
                }
            } else if kind == Kind::Rule
                || label.is_empty()
                || (heading.is_some() && content.inlines.len() == 1)
            {
                children.extend(run);
            } else {
                let mut node = text_node(label, None);
                node.set_bounds(rect_to_accesskit(bounds));
                children.push(builder.push_node(path, node, run.into_iter().collect()));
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
            return;
        };
        block.set_bounds(rect_to_accesskit(self.rect));
        path.push(self.children.len());
        nodes.push(builder.push_node(path, block, children));
        path.pop();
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
