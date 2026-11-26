//! Interaction-only link fragments embedded in a painted rich paragraph.
//! Ordinary Link owns activation/focus/accessibility. Shared geometry is confined
//! to the UI thread. Layout hands the shaped fragments to the ordinary link;
//! no RefCell borrow crosses event dispatch.

use crate::{
    AccessibilityBuilder, FontContext, GuiResult,
    graphics::{Canvas, Point, Rect},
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
    pub text: Vec<Rect>,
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
}

impl<T> LinkArea<T> {
    pub fn new(action: Action<T>, style: LinkStyle, geometry: Rc<RefCell<Geometry>>) -> Self {
        Self {
            link: Link::with_style(action, style),
            geometry,
        }
    }
}

impl<T: Clone> Widget<Intent<T>> for LinkArea<T> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Intent<T>> {
        if let Some((_, trigger)) = ContextMenuTrigger::from_event(
            &event,
            |p| self.link.contains(p),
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

        self.link
            .handle_event(event)
            .map_message(|action| Intent::Activate(action.message))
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

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        let geometry = self.geometry.borrow();
        self.link
            .place_fragments(rect, geometry.origin, &geometry.fragments);
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, _fonts: &FontContext, _caret: bool) -> GuiResult<()> {
        self.link.draw_focus(canvas);
        let geometry = self.geometry.borrow();
        self.link
            .draw_hover(canvas, geometry.origin, &geometry.text);

        Ok(())
    }
}
