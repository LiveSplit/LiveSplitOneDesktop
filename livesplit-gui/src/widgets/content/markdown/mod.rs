//! Cached native Markdown paragraphs, images and keyboard-accessible links.
//!
//! Documents and decoded image snapshots are immutable. The caller supplies all
//! typography and link actions; parsing, network IO and native launching never
//! happen during layout or painting. Paragraph caches are valid only for their
//! width and explicit FontContext resource identity.

mod hints;
mod link_area;
#[cfg(all(test, win32_backend))]
mod menu_tests;
#[cfg(native_text)]
mod native;
mod paragraph;
mod resources;
mod selection;
mod shape;
#[cfg(test)]
mod tests;

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, RichClipboard,
    graphics::{Canvas, Image, Point, Rect, text::TextDirection},
    interaction::events::CursorIcon,
    text::markdown::{Block, Document, Kind},
    widgets::{
        Column, ContextMenuTrigger, Event, Flexible, Insets, Measure, OverlayProducer, Padding,
        Row, TabStart, Update, VerticalAlign, Widget,
        content::markdown::{link_area::Intent, paragraph::ParagraphView},
        overlays::link_menu::{Choice, Menu},
    },
};
pub use crate::{
    appearance::styles::MarkdownStyle,
    widgets::content::markdown::{
        resources::MarkdownImageHandle, selection::Labels as MarkdownLabels,
    },
};
use accesskit::{Action, ActionRequest, NodeId};
use std::{collections::HashMap, sync::Arc};

/// An immutable snapshot of successfully decoded images, keyed by resolved URL.
/// Missing images retain their authored alternative text. Publish replacements
/// through MarkdownImageHandle to keep the viewer mounted; snapshots are never
/// mutated while the viewer is drawing.
pub type MarkdownImages = HashMap<String, Image>;

/// A native, read-only selectable document with rich Copy and platform navigation.
/// Link messages use ordinary widget routing; its image input never performs IO
/// or schedules frames on the caller's behalf.
pub struct Markdown<T> {
    body: Box<dyn Widget<T>>,
}

impl<T> Widget<T> for Markdown<T> {
    fn single_child(&self) -> Option<&dyn Widget<T>> {
        Some(&*self.body)
    }

    fn single_child_mut(&mut self) -> Option<&mut dyn Widget<T>> {
        Some(&mut *self.body)
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<T> {
        self.body.handle_event(event)
    }
}

pub(crate) struct Retained<T> {
    content: Column<Intent<T>>,
    menu: Menu<T>,
    selection: selection::State,
}

impl<T: Clone + 'static> Markdown<T> {
    pub(crate) fn for_window(
        document: Arc<Document>,
        images: MarkdownImageHandle,
        style: MarkdownStyle,
        popups: &OverlayProducer,
        labels: MarkdownLabels,
        clipboard: RichClipboard,
        link_action: impl FnMut(&str, &str) -> T,
    ) -> Self {
        #[cfg(native_text)]
        if let Some(surface) = crate::platform::controls::document::Body::new(labels.document) {
            surface.set_menu_labels(
                labels.link.open,
                labels.link.copy_address,
                labels.copy,
                labels.select_all,
            );
            return Self {
                body: Box::new(native::DocumentView::new(
                    surface,
                    document,
                    images,
                    style,
                    link_action,
                )),
            };
        }
        Self {
            body: Box::new(Self::with_overlays(
                document,
                images,
                style,
                popups,
                labels,
                clipboard,
                link_action,
            )),
        }
    }

    /// Link actions are captured once at construction. The target has already
    /// been resolved/validated by Document::resolve_urls; labels remain authored.
    pub(crate) fn with_overlays(
        document: Arc<Document>,
        images: MarkdownImageHandle,
        style: MarkdownStyle,
        popups: &OverlayProducer,
        labels: MarkdownLabels,
        clipboard: RichClipboard,
        mut link_action: impl FnMut(&str, &str) -> T,
    ) -> Retained<T> {
        let menu = Menu::new(labels.link, popups, clipboard.clone());
        let selection = selection::State::new(document.clone(), labels, clipboard);
        let mut content = Column::new().spacing(style.block_spacing);
        let mut index = 0;

        while index < document.blocks.len() {
            let left = section_left(&document.blocks[index], &style);
            if let Kind::TableCell { row, .. } = document.blocks[index].kind {
                let mut cells = Row::new().vertical_align(VerticalAlign::Stretch);

                while index < document.blocks.len()
                    && matches!(
                        document.blocks[index].kind,
                        Kind::TableCell { row: current, .. } if current == row
                    )
                {
                    cells = cells.push(
                        Flexible::new(
                            ParagraphView::new(
                                document.clone(),
                                index,
                                images.clone(),
                                style.clone(),
                                popups,
                                &mut link_action,
                            )
                            .with_selection(selection.block(index)),
                        )
                        .grow(1.0)
                        .shrink(1.0)
                        .min_width(0.0),
                    );

                    index += 1;
                }

                content = push_section_block(content, left, cells);
            } else {
                content = push_section_block(
                    content,
                    left,
                    ParagraphView::new(
                        document.clone(),
                        index,
                        images.clone(),
                        style.clone(),
                        popups,
                        &mut link_action,
                    )
                    .with_selection(selection.block(index)),
                );

                index += 1;
            }
        }

        Retained {
            content,
            selection,
            menu,
        }
    }
}

// The section margin insets a whole row from the left. List and quote
// nesting below it instead follows each paragraph's reading direction.
fn section_left(block: &Block, style: &MarkdownStyle) -> f32 {
    block.section_depth as f32 * style.indent
}

fn paragraph_insets(block: &Block, style: &MarkdownStyle, direction: TextDirection) -> Insets {
    let padding = if matches!(block.kind, Kind::Code | Kind::TableCell { .. }) {
        MarkdownStyle::BLOCK_PADDING
    } else {
        0.0
    };
    // Inline links have padding just like standalone Link controls. Reserve
    // that gutter inside every paragraph, including those without links, so
    // their text stays aligned and edge links keep a complete outline when a
    // scroll viewport clips exactly at the document bounds. Existing code /
    // table padding already provides room; do not add a second gutter there.
    let horizontal = padding.max(style.link.padding_x);
    let vertical = padding.max(style.link.padding_y);
    let indent = block.indent as f32 * style.list_indent + block.quote_depth as f32 * style.indent;
    let (left, right) = match direction {
        TextDirection::LTR => (horizontal + indent, horizontal),
        TextDirection::RTL => (horizontal, horizontal + indent),
    };
    Insets {
        left,
        right,
        top: vertical,
        bottom: vertical,
    }
}

fn push_section_block<T: 'static>(
    column: Column<T>,
    left: f32,
    block: impl Widget<T> + 'static,
) -> Column<T> {
    // Inset an entire table row before dividing the remaining width into
    // cells. Ordinary Markdown has no section margin and needs no wrapper.
    if left > 0.0 {
        column.push(Padding::new(
            Insets {
                left,
                ..Insets::default()
            },
            block,
        ))
    } else {
        column.push(block)
    }
}

// Only activation leaves the document as an application message. A context
// request captures a destination for this opening without navigating to it.
fn activation<T>(mut update: Update<Intent<T>>) -> Update<T> {
    let message = match update.message.take() {
        Some(Intent::Activate(message)) => Some(message),
        _ => None,
    };
    update.replace_message(message)
}

impl<T> Widget<T> for Retained<T> {
    fn set_viewport(&mut self, viewport: Rect) {
        self.selection.set_viewport(viewport);
    }

    fn captures_pointer(&self) -> bool {
        self.selection.captures_pointer()
    }

    fn frame_request(&self) -> FrameRequest {
        self.content
            .frame_request()
            .merge(self.selection.frame_request())
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<T> {
        if let Event::PopupResult(result) = &event {
            match self.menu.finish(result) {
                Some(Choice::Open(message)) => return Update::with_message(message),
                Some(Choice::CopySelection) => self.selection.copy(),
                Some(Choice::SelectAll) => {
                    self.content.clear_focus();
                    return Update::redraw_if(self.selection.select_all());
                }
                None => {}
            }
        }

        if let Some((window, fallback)) = ContextMenuTrigger::from_event(
            &event,
            |p| self.selection.rect.contains(p),
            || {
                self.has_focus()
                    .then(|| self.selection.focus_caret().unwrap_or(self.selection.rect))
            },
        ) {
            // Ask the children before transferring pointer focus. A wrapped
            // link owns only its shaped fragments, while keyboard invocation
            // belongs to the focused child even when a different link is hovered.
            let mut update = self.content.handle_event(event);
            let (target, trigger) = match update.message.take() {
                Some(Intent::Menu(target, trigger)) => (Some(target), trigger),
                _ => (None, fallback),
            };
            if matches!(trigger, ContextMenuTrigger::Pointer(_)) {
                self.content.clear_focus();
                self.selection.focus();
            }
            update.needs_redraw |=
                self.menu
                    .open(window, trigger, target, Some(self.selection.menu_actions()));
            return update.replace_message(None);
        }

        activation(self.selection.handle(&mut self.content, event))
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        let mut children = Vec::new();
        path.push(0);
        self.content
            .append_accessibility(builder, path, &mut children);
        path.pop();
        path.push(1);
        nodes.push(self.selection.append_document(builder, path, children));
        path.pop();
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<T> {
        match path.split_first() {
            Some((0, rest)) => {
                // Assistive technology must hand off the same exclusive editing
                // ownership as pointer and Tab focus, including its live lease.
                let cleared = request.action == Action::Focus && self.selection.clear_focus();
                let mut update = self.content.handle_accessibility_action(rest, request);
                update.needs_redraw |= cleared;
                activation(update)
            }
            Some((1, [])) => activation(
                self.selection
                    .accessibility_action(&mut self.content, request),
            ),
            _ => Update::none(),
        }
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.content.tab_start()
    }

    fn has_focus(&self) -> bool {
        self.selection.view.focused.get() || self.content.has_focus()
    }

    fn contains_focused_text(&self, point: Point) -> bool {
        self.selection.view.focused.get() && self.selection.selected_at(point)
    }

    fn clear_focus(&mut self) -> bool {
        self.selection.clear_focus() | self.content.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.clear_focus();
        self.content.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.clear_focus();
        self.content.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        if self.selection.view.focused.get() {
            // Text selection owns an editing target for Copy, but is not a Tab
            // stop. Release it before entering a link or leaving this subtree,
            // so a parent cannot focus another control while it remains active.
            self.selection.clear_focus();

            if backwards {
                self.content.focus_last()
            } else {
                self.content.focus_first()
            }
        } else {
            self.content.advance_focus_within(backwards)
        }
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.selection
            .focused_rect()
            .or_else(|| self.content.focused_rect())
    }

    fn cursor_icon(&self) -> CursorIcon {
        let cursor = self.content.cursor_icon();

        if cursor == CursorIcon::Default {
            self.selection.cursor()
        } else {
            cursor
        }
    }

    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        self.content.measure(fonts, width)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.selection.rect = rect;
        self.content.layout(fonts, rect)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.selection.editing(self.content.has_focus())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret: bool) -> GuiResult<()> {
        self.content.draw(canvas, fonts, caret)
    }
}
