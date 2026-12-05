//! Bridges the parsed document and widget intents to a system text view.
//! The system owns selection, layout, clipboard fragments and accessibility.
//! Image revisions replace attachments in place to preserve selected ranges.

use crate::{
    EditingContext, FontContext, FrameRequest, GuiResult,
    graphics::{Point, Rect},
    platform::controls::document::{Body, Link},
    text::{
        editor::{
            EditCommand,
            editing::{Availability, Focus},
        },
        markdown::{Content, Document, Kind},
    },
    widgets::{
        Event, MarkdownImageHandle, MarkdownStyle, Measure, ScrollRequest, Update, Widget,
        content::markdown::{hints, paragraph_insets, section_left},
    },
};
use std::{rc::Rc, sync::Arc};

pub(crate) struct DocumentView<T> {
    body: Rc<Body>,
    images: MarkdownImageHandle,
    pictures: Vec<Picture>,
    revision: Option<u64>,
    links: Vec<T>,
    bounds: Rect,
    viewport: Option<Rect>,
    focus: Focus,
}

struct Picture {
    source: String,
    /// A snapshot can change after any one picture downloads. Only re-encode
    /// the bitmaps whose pixels actually changed.
    pixels: Option<u32>,
}

impl<T> DocumentView<T> {
    pub(crate) fn new(
        body: Body,
        document: Arc<Document>,
        images: MarkdownImageHandle,
        style: MarkdownStyle,
        mut action: impl FnMut(&str, &str) -> T,
    ) -> Self {
        let mut links = Vec::new();
        let mut pictures = Vec::new();
        body.begin(&style);
        for block in &document.blocks {
            let direction = block.direction();
            body.paragraph(
                block,
                &style,
                direction,
                paragraph_insets(block, &style, direction),
                section_left(block, &style),
            );
            if block.kind == Kind::Rule {
                body.divider();
            }
            let projected = hints::project(block);
            // Assign one action index per accepted native URL. The projection
            // and the spans below use UTF-16 offsets; an attachment is one unit,
            // regardless of the length of its alternative text.
            let mut anchors = projected
                .anchors
                .iter()
                .filter_map(|anchor| {
                    if anchor.range.is_empty() {
                        return None;
                    }
                    let url = Link::new(&anchor.target)?;
                    let index = links.len();
                    links.push(action(&anchor.target, &anchor.label));
                    Some((&anchor.range, index, url))
                })
                .peekable();
            let mut offset = 0;
            for span in &block.spans {
                let (value, picture) = match &span.content {
                    Content::Text(value) => (value, false),
                    Content::Image { source, alt, .. } => {
                        pictures.push(Picture {
                            source: source.clone(),
                            pixels: None,
                        });
                        (alt, true)
                    }
                };
                while anchors
                    .peek()
                    .is_some_and(|(range, _, _)| range.end <= offset)
                {
                    anchors.next();
                }
                let link = anchors
                    .peek()
                    .filter(|(range, _, _)| range.contains(&offset))
                    .map(|(_, i, url)| (*i, url));
                let help = projected
                    .hints
                    .iter()
                    .rev()
                    .find(|h| h.range.contains(&offset))
                    .map_or("", |h| h.text.as_str());
                body.append(value, &span.format, picture, link, help);
                offset += span.content.utf16_len();
            }
        }
        body.finish();
        Self {
            body: Rc::new(body),
            images,
            pictures,
            revision: None,
            links,
            bounds: Rect::default(),
            viewport: None,
            focus: Focus::default(),
        }
    }

    fn sync_images(&mut self) {
        if self.pictures.is_empty() || self.revision == Some(self.images.revision()) {
            return;
        }
        let (revision, images) = self.images.snapshot();
        for (index, picture) in self.pictures.iter_mut().enumerate() {
            let image = images.get(&picture.source);
            let pixels = image.map(|image| image.unique_id());
            if pixels != picture.pixels {
                let png = image.and_then(|image| image.encode_png());
                if image.is_some() && png.is_none() {
                    crate::diagnostics::report(format_args!(
                        "Cannot encode Markdown image for native display"
                    ));
                }
                self.body.set_image(index, png.as_deref());
                picture.pixels = pixels;
            }
        }
        self.revision = Some(revision);
    }

    fn focus_link(&mut self, index: Option<usize>) -> bool {
        index.is_some_and(|i| i < self.links.len() && self.body.focus_link(i))
    }
}

impl<T: Clone> Widget<T> for DocumentView<T> {
    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        self.sync_images();
        Ok(Measure {
            width,
            height: self.body.height(width),
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.bounds = rect;
        self.sync_images();
        self.body.height(rect.width());
        Ok(())
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<T> {
        match event {
            Event::PresentNativeText(frame) => {
                let mut clip = self.bounds;
                if !clip.intersect(self.viewport.unwrap_or(self.bounds)) {
                    // A zero-size host keeps the document's responder and its
                    // selected ranges alive while the user scrolls past it.
                    clip = Rect::new_empty();
                }
                frame
                    .documents
                    .publish(self.body.clone(), self.bounds, clip);
            }
            Event::Frame { .. } if self.body.deadline().is_some() => {
                return Update {
                    message: self
                        .body
                        .take_link()
                        .and_then(|i| self.links.get(i))
                        .cloned(),
                    scroll_request: self.body.take_reveal().map(|rect| {
                        ScrollRequest::ByAndReveal {
                            delta: 0.0,
                            rect: rect.with_offset((self.bounds.left, self.bounds.top)),
                        }
                    }),
                    ..Update::redraw()
                };
            }
            Event::Edit { command, .. } if self.has_focus() => match command {
                EditCommand::Copy => self.body.copy(),
                EditCommand::SelectAll => self.body.select_all(),
                _ => {}
            },
            _ => {}
        }
        Update::none()
    }

    fn frame_request(&self) -> FrameRequest {
        FrameRequest::deadline(self.body.deadline())
    }

    fn has_focus(&self) -> bool {
        self.body.focused()
    }

    fn contains_focused_text(&self, point: Point) -> bool {
        self.has_focus()
            && self.bounds.contains(point)
            && self.viewport.is_none_or(|r| r.contains(point))
    }

    fn clear_focus(&mut self) -> bool {
        self.focus.reset();
        let was = self.has_focus();
        if was {
            self.body.clear_focus();
        }
        was
    }

    fn focus_first(&mut self) -> bool {
        self.focus_link(Some(0))
    }

    fn focus_last(&mut self) -> bool {
        self.focus_link(self.links.len().checked_sub(1))
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        let next = match self.body.focused_link() {
            Some(i) if backwards => i.checked_sub(1),
            Some(i) => Some(i + 1),
            None if backwards => self.links.len().checked_sub(1),
            None => Some(0),
        };
        if self.focus_link(next) {
            true
        } else {
            self.clear_focus();
            false
        }
    }

    fn editing(&self) -> Option<EditingContext> {
        self.has_focus().then(|| {
            EditingContext::new(
                self.focus.token(),
                Availability {
                    can_copy: self.body.selection(),
                    can_select_all: self.body.has_text(),
                    ..Default::default()
                },
            )
        })
    }
}
