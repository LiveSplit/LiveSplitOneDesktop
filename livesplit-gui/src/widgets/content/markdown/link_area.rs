//! Interaction-only link fragments embedded in a painted rich paragraph.
//! Ordinary Link owns activation/focus/accessibility. Shared geometry is confined
//! to the UI thread, has no callbacks or strong cycles, and is borrowed only for
//! hit testing; no RefCell borrow crosses event dispatch.

use crate::{
    AccessibilityBuilder, FontContext, GuiResult,
    graphics::{Canvas, Color, Paint, Point, Rect},
    interaction::events::CursorIcon,
    widgets::{
        ButtonData, ContextMenuTrigger, Event, Link, LinkStyle, Update, Widget,
        overlays::link_menu::Destination,
    },
};
use accesskit::{ActionRequest, NodeId};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
pub struct Geometry {
    pub fragments: Vec<Rect>,
    pub underlines: Vec<Rect>,
    pub origin: Point,
}

#[derive(Clone)]
pub struct Action<T> {
    pub label: String,
    pub address: Rc<str>,
    pub message: T,
}

impl<T> ButtonData for Action<T> {
    fn label(&self) -> &str {
        &self.label
    }

    fn link_url(&self) -> Option<&str> {
        Some(&self.address)
    }
}

pub enum Intent<T> {
    Activate(T),
    Menu(Destination<T>, ContextMenuTrigger),
}

pub struct LinkArea<T> {
    link: Link<Action<T>>,
    geometry: Rc<RefCell<Geometry>>,
    hover_color: Color,
    padding: Point,
}

impl<T> LinkArea<T> {
    pub fn new(action: Action<T>, style: LinkStyle, geometry: Rc<RefCell<Geometry>>) -> Self {
        Self {
            hover_color: style.colors.hover_text,
            padding: Point::new(style.padding_x, style.padding_y),
            link: Link::with_style(action, style),
            geometry,
        }
    }

    fn contains(&self, position: Point) -> bool {
        let geometry = self.geometry.borrow();
        let local = position - geometry.origin;
        geometry
            .fragments
            .iter()
            .any(|rect| rect.contains(Point::new(local.x, local.y)))
    }

    fn pointer(&mut self, position: Point) -> bool
    where
        T: Clone,
    {
        let hit = self.contains(position);

        // A wrapped link's union includes unrelated text. Feed Link an outside
        // pointer for those gaps while retaining its standard press/release rules.
        self.link
            .handle_event(Event::PointerPosition {
                position: if hit {
                    position
                } else {
                    Point::new(f32::MIN, f32::MIN)
                },
            })
            .needs_redraw
    }
}

impl<T: Clone> Widget<Intent<T>> for LinkArea<T> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Intent<T>> {
        if let Some((_, trigger)) = ContextMenuTrigger::from_event(
            &event,
            |p| self.contains(p),
            || self.link.focused_rect(),
        ) {
            return Update::with_message(Intent::Menu(
                Destination {
                    address: self.link.data().address.clone(),
                    activation: self.link.data().message.clone(),
                },
                trigger,
            ));
        }

        match event {
            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                Update::redraw_if(self.pointer(position))
            }
            Event::MouseInput {
                position: Some(position),
                ..
            } => {
                let changed = self.pointer(position);
                let mut update = self
                    .link
                    .handle_event(event)
                    .map_message(|action| Intent::Activate(action.message));
                update.needs_redraw |= changed;
                update
            }
            _ => self
                .link
                .handle_event(event)
                .map_message(|action| Intent::Activate(action.message)),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        self.link.append_accessibility(builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Intent<T>> {
        self.link
            .handle_accessibility_action(path, request)
            .map_message(|action| Intent::Activate(action.message))
    }

    fn has_focus(&self) -> bool {
        self.link.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.link.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.link.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.link.focus_last()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.link.focused_rect()
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.link.cursor_icon()
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.link.layout(fonts, rect)
    }

    fn draw(&mut self, canvas: &Canvas, _fonts: &FontContext, _caret: bool) -> GuiResult<()> {
        let focused = self.link.has_focus();
        let hovered = self.link.is_hovered();

        if !focused && !hovered {
            return Ok(());
        }

        let geometry = self.geometry.borrow();

        // Paragraph geometry describes the text rather than a padded control.
        // Give each wrapped fragment the same breathing room and inside stroke
        // as an ordinary Link. The union can cover other lines and must never
        // become a second, rectangular focus treatment owned by the paragraph.
        if focused {
            for rect in &geometry.fragments {
                self.link.draw_focus(
                    canvas,
                    rect.with_offset(geometry.origin).with_outset(self.padding),
                );
            }
        }

        // Hover changes only retained decoration; rich paragraphs must not be
        // reshaped on pointer motion. Ordinary Link remains the state owner.
        if hovered {
            let mut paint = Paint::default();
            paint.set_color(self.hover_color);

            for rect in &geometry.underlines {
                canvas.draw_rect(rect.with_offset(geometry.origin), &paint);
            }
        }

        Ok(())
    }
}
