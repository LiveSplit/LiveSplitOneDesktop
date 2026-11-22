//! One cached Markdown block and its inline link interaction children.
//! Shared container routing owns focus/accessibility dispatch. Geometry handles
//! have UI-thread ownership only; shaping publishes them before child layout.

use crate::{
    AccessibilityBuilder, FontContext, FrameRequest, GuiResult, PopupCommandProducer,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    graphics::{Canvas, Paint, Point, Rect, Sampling, paint, text::LayoutFonts},
    interaction::events::CursorIcon,
    text::markdown::{Content, Document, Kind},
    widgets::{
        Event, Insets, MarkdownImageHandle, MarkdownImages, MarkdownStyle, Measure, Update, Widget,
        containers::child_dispatch::{self, ChildEventRouter},
        content::markdown::{
            hints::{self, Anchor, Hint},
            link_area::{Action, Geometry, Intent, LinkArea},
            selection::{self, BlockSelection},
            shape::{self, Shape},
        },
        overlays::tooltip::state::State as TooltipState,
    },
};
use accesskit::{ActionRequest, Node, NodeId, Role};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[cfg(test)]
mod focus_tests;

struct Cache {
    fonts: LayoutFonts,
    width: f32,
    revision: u64,
    images: Arc<MarkdownImages>,
    shape: Rc<Shape>,
}

pub struct ParagraphView<T> {
    document: Arc<Document>,
    index: usize,
    images: MarkdownImageHandle,
    style: MarkdownStyle,
    children: Vec<Box<dyn Widget<Intent<T>>>>,
    geometry: Vec<Rc<RefCell<Geometry>>>,
    anchors: Vec<Anchor>,
    text: String,
    hints: Vec<Hint>,
    tooltip: TooltipState,
    hovered_hint: Option<(usize, usize)>,
    router: ChildEventRouter,
    cache: Option<Cache>,
    rect: Rect,
    selection: Option<BlockSelection>,
    selection_paint: selection::Paint,
    #[cfg(test)]
    pub shapes: usize,
}

// Logical padding around code and table cells, separate from nesting indentation.
const BLOCK_PADDING: f32 = 8.0;
const RULE_HEIGHT: f32 = 1.0;

impl<T: Clone + 'static> ParagraphView<T> {
    pub fn new(
        document: Arc<Document>,
        index: usize,
        images: MarkdownImageHandle,
        style: MarkdownStyle,
        popups: &PopupCommandProducer,
        action: &mut impl FnMut(&str, &str) -> T,
    ) -> Self {
        let block = &document.blocks[index];
        let interactions = hints::project(block);

        let mut children = Vec::<Box<dyn Widget<Intent<T>>>>::new();
        let mut geometry = Vec::new();

        for anchor in &interactions.anchors {
            let shape = Rc::new(RefCell::new(Geometry::default()));
            let message = action(&anchor.target, &anchor.label);
            // A linked decorative image may have an empty alt label. Give its
            // keyboard/accessibility action a destination name without changing
            // the authored document text or adding a visible caption.
            let label = if anchor.label.is_empty() {
                anchor.target.clone()
            } else {
                anchor.label.clone()
            };

            children.push(Box::new(LinkArea::new(
                Action { label, message },
                Rc::from(anchor.target.as_str()),
                style.link.clone(),
                shape.clone(),
            )));
            geometry.push(shape);
        }

        Self {
            document,
            index,
            images,
            tooltip: TooltipState::new("", style.tooltip.clone(), popups),
            hovered_hint: None,
            style,
            children,
            geometry,
            anchors: interactions.anchors,
            text: interactions.text,
            hints: interactions.hints,
            router: ChildEventRouter::default(),
            cache: None,
            rect: Rect::new_empty(),
            selection: None,
            selection_paint: selection::Paint::default(),
            #[cfg(test)]
            shapes: 0,
        }
    }
}

impl<T> ParagraphView<T> {
    pub fn with_selection(mut self, selection: BlockSelection) -> Self {
        self.selection = Some(selection);
        self
    }

    fn insets(&self) -> Insets {
        let block = &self.document.blocks[self.index];
        let padding = if matches!(block.kind, Kind::Code | Kind::TableCell { .. }) {
            BLOCK_PADDING
        } else {
            0.0
        };
        // Inline links have padding just like standalone Link controls. Reserve
        // that gutter inside every paragraph, including those without links, so
        // their text stays aligned and edge links keep a complete outline when a
        // scroll viewport clips exactly at the document bounds. Existing code /
        // table padding already provides room; do not add a second gutter there.
        let horizontal = padding.max(self.style.link.padding_x);
        let vertical = padding.max(self.style.link.padding_y);
        Insets {
            left: horizontal
                + block.indent as f32 * self.style.list_indent
                + block.quote_depth as f32 * self.style.indent,
            right: horizontal,
            top: vertical,
            bottom: vertical,
        }
    }

    fn prepare(&mut self, fonts: &FontContext, width: f32) {
        let insets = self.insets();
        let width = (width - insets.left - insets.right).max(1.0);
        let revision = self.images.revision();

        if let Some(cache) = &mut self.cache
            && cache.width == width
            && cache.fonts.matches(fonts)
        {
            if cache.revision == revision {
                return;
            }

            let (_, images) = self.images.snapshot();
            let changed = self.document.blocks[self.index].spans.iter().any(|span| {
                let Content::Image { source, .. } = &span.content else {
                    return false;
                };

                cache.images.get(source).map(|image| image.unique_id())
                    != images.get(source).map(|image| image.unique_id())
            });

            if !changed {
                cache.revision = revision;
                cache.images = images;
                return;
            }
        }

        let (_, images) = self.images.snapshot();

        let shape = shape::shape(
            fonts,
            &self.document.blocks[self.index],
            &images,
            &self.style,
            width,
            &self.anchors,
            &self.hints,
        );

        for (index, geometry) in self.geometry.iter().enumerate() {
            let mut geometry = geometry.borrow_mut();
            geometry.fragments.clone_from(&shape.links[index]);
            geometry.underlines.clone_from(&shape.underlines[index]);
        }

        self.cache = Some(Cache {
            fonts: LayoutFonts::new(fonts),
            width,
            revision,
            images,
            shape: Rc::new(shape),
        });
        #[cfg(test)]
        {
            self.shapes += 1;
        }
    }
}

impl<T> Widget<Intent<T>> for ParagraphView<T> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Intent<T>> {
        let mut changed = false;

        if let Event::PointerPosition { position } | Event::CursorMoved { position, .. } = &event {
            let insets = self.insets();
            let origin = Point::new(self.rect.left + insets.left, self.rect.top + insets.top);
            let hit = self.cache.as_ref().and_then(|cache| {
                cache
                    .shape
                    .hints
                    .iter()
                    .enumerate()
                    .rev()
                    .find_map(|(index, fragments)| {
                        fragments.iter().enumerate().find_map(|(fragment, rect)| {
                            rect.with_offset(origin)
                                .contains(*position)
                                .then_some((index, fragment))
                        })
                    })
            });

            if hit != self.hovered_hint {
                changed |= self.tooltip.handle_event(Event::CursorLeft);
                self.hovered_hint = hit;

                if let Some((index, fragment)) = hit {
                    changed |= self.tooltip.set_text(&self.hints[index].text);

                    if let Some(cache) = &self.cache {
                        self.tooltip.rect = cache.shape.hints[index][fragment].with_offset(origin);
                        // Passive pointer refresh runs after layout. Measure a
                        // newly discovered title here so it can arm its deadline
                        // immediately, without waiting for another mouse move.
                        self.tooltip.measure(cache.fonts.fonts());
                    }
                } else {
                    changed |= self.tooltip.set_text("");
                    self.tooltip.rect = Rect::new_empty();
                }
            }
        }

        changed |= self.tooltip.handle_event(event.clone());
        let mut update = self.router.dispatch(&mut self.children, event);
        update.needs_redraw |= changed;
        update
    }

    fn frame_request(&self) -> FrameRequest {
        child_dispatch::frame_request_in_children(&self.children)
            .merge(self.tooltip.frame_request())
    }

    fn has_focus(&self) -> bool {
        child_dispatch::has_focus_in_children(&self.children)
    }

    fn clear_focus(&mut self) -> bool {
        child_dispatch::clear_focus_in_children(&mut self.children)
    }

    fn focus_first(&mut self) -> bool {
        child_dispatch::focus_first_in_children(&mut self.children)
    }

    fn focus_last(&mut self) -> bool {
        child_dispatch::focus_last_in_children(&mut self.children)
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        child_dispatch::advance_focus_in_children(&mut self.children, backwards)
    }

    fn focused_rect(&self) -> Option<Rect> {
        child_dispatch::focused_rect_in_children(&self.children)
    }

    fn cursor_icon(&self) -> CursorIcon {
        child_dispatch::cursor_icon_in_children(&self.children)
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Intent<T>> {
        child_dispatch::route_accessibility_action(&mut self.children, path, request)
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        if !is_accessible_rect(self.rect) {
            return;
        }

        let mut children = Vec::new();
        child_dispatch::append_accessibility_children(&self.children, builder, path, &mut children);

        if let Some(selection) = &self.selection {
            // The paragraph and its text run reserve paths beyond inline links.
            path.push(self.children.len() + 1);
            selection.append_text(self.index, builder, path, &mut children);
            path.pop();
        }

        let kind = self.document.blocks[self.index].kind;
        let mut node = Node::new(if matches!(kind, Kind::Heading(_)) {
            Role::Heading
        } else {
            Role::Paragraph
        });

        if let Kind::Heading(level) = kind {
            node.set_level(usize::from(level));
        }

        node.set_label(self.text.as_str());
        node.set_bounds(rect_to_accesskit(self.rect));
        // Reserve a disjoint path from inline children, whose indices start at 0.
        path.push(self.children.len());
        nodes.push(builder.push_node(path, node, children));
        path.pop();
    }

    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        self.tooltip.measure(fonts);

        if self.document.blocks[self.index].kind == Kind::Rule {
            return Ok(Measure {
                width,
                height: RULE_HEIGHT,
            });
        }

        self.prepare(fonts, width);
        let insets = self.insets();
        Ok(Measure {
            width,
            height: self
                .cache
                .as_ref()
                .map_or(0.0, |cache| cache.shape.paragraph.height())
                + insets.top
                + insets.bottom,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.tooltip.measure(fonts);

        if self.rect != rect {
            // Scrolling/resizing invalidates a hover's screen anchor. A fresh
            // pointer refresh will arm help at the newly laid-out fragment.
            self.tooltip.clear_target();
            self.hovered_hint = None;
        }

        self.rect = rect;
        self.prepare(fonts, rect.width());
        let insets = self.insets();
        let origin = Point::new(rect.left + insets.left, rect.top + insets.top);

        if let Some(selection) = &self.selection {
            let mut layout = selection.layout.borrow_mut();
            layout.origin = origin;
            layout.rect = rect;
            let shape = self.cache.as_ref().map(|cache| cache.shape.clone());

            if !layout
                .shape
                .as_ref()
                .zip(shape.as_ref())
                .is_some_and(|(old, new)| Rc::ptr_eq(old, new))
            {
                layout.caret.set(None);
            }

            layout.shape = shape;
        }

        // Only final placement can invalidate a popup anchor. Flex measurement
        // probes may reshape at several temporary widths during an ordinary
        // redraw; cancelling there prevents table help from ever reaching its
        // hover deadline even when the final geometry is unchanged.
        if let Some((index, fragment)) = self.hovered_hint {
            let current = self.cache.as_ref().and_then(|cache| {
                cache
                    .shape
                    .hints
                    .get(index)?
                    .get(fragment)
                    .map(|rect| rect.with_offset(origin))
            });

            if current != Some(self.tooltip.rect) {
                self.tooltip.clear_target();
                self.hovered_hint = None;
            }
        }

        for (geometry, child) in self.geometry.iter().zip(&mut self.children) {
            let bounds = {
                let mut geometry = geometry.borrow_mut();
                geometry.origin = origin;
                let mut bounds = Rect::new_empty();

                for fragment in &geometry.fragments {
                    bounds.join(*fragment);
                }

                bounds.with_offset(origin)
            };

            child.layout(fonts, bounds)?;
        }

        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret: bool) -> GuiResult<()> {
        let block = &self.document.blocks[self.index];
        let mut paint = Paint::default();

        if matches!(block.kind, Kind::Code | Kind::TableCell { .. }) {
            paint.set_color(self.style.code_background);
            canvas.draw_rect(self.rect, &paint);
        }

        if block.kind == Kind::Rule {
            paint.set_color(self.style.border);
            canvas.draw_rect(self.rect, &paint);
            return Ok(());
        }

        if block.quote_depth > 0 {
            paint.set_color(self.style.border);

            canvas.draw_rect(
                Rect::from_xywh(
                    self.rect.left,
                    self.rect.top,
                    RULE_HEIGHT,
                    self.rect.height(),
                ),
                &paint,
            );
        }

        let Some(cache) = &self.cache else {
            return Ok(());
        };
        let insets = self.insets();
        let origin = Point::new(self.rect.left + insets.left, self.rect.top + insets.top);

        if let Some(selection) = &self.selection {
            self.selection_paint.draw(
                canvas,
                &cache.shape,
                self.index,
                selection,
                origin,
                &self.style,
            );
        }

        if let Some(marker) = &cache.shape.marker {
            marker.paint(
                canvas,
                Point::new(
                    origin.x - self.style.marker_gap - marker.longest_line(),
                    origin.y + cache.shape.paragraph.alphabetic_baseline()
                        - marker.alphabetic_baseline(),
                ),
            );
        }

        cache.shape.paragraph.paint(canvas, origin);

        for picture in &cache.shape.pictures {
            let rect = picture.rect.with_offset(origin);

            if let Some(image) = &picture.image {
                // Images scaled to fit the text width average their detail,
                // like every other image the UI shows.
                canvas.draw_image_rect(
                    image,
                    None,
                    rect,
                    Sampling::LinearMipmapLinear,
                    &Paint::default(),
                );
            } else {
                picture
                    .alternative
                    .paint(canvas, Point::new(rect.left, rect.top));
            }

            if self.selection_paint.contains(picture.text_offset)
                && let Some(selection) = &self.selection
                && selection.view.focused.get()
            {
                // Opaque images cover the text selection background. An outline
                // makes their atomic copied range visible as well.
                let mut selected = Paint::default();
                selected
                    .set_style(paint::Style::Stroke)
                    .set_stroke_width(self.style.link.focused_border_width)
                    .set_color(if selection.view.window_active.get() {
                        self.style.selection
                    } else {
                        self.style.unfocused_selection
                    });
                canvas.draw_rect(rect, &selected);
            }
        }

        for child in &mut self.children {
            child.draw(canvas, fonts, caret)?;
        }

        Ok(())
    }
}

impl<T> Drop for ParagraphView<T> {
    fn drop(&mut self) {
        // The paragraph owns its hint source, so removal must also retire any
        // visible popup even when no final pointer-leave event is delivered.
        self.tooltip.close_tooltip();
    }
}

#[cfg(test)]
mod tests;
