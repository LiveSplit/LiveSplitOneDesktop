//! Replaceable child-widget storage and forwarding of the widget protocol.
//!
//! The application chooses replacements and processes messages. Keep slot handles
//! and their widget on the same UI thread; native window lifetimes belong elsewhere.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    graphics::{Canvas, Point, Rect},
    interaction::events::CursorIcon,
    widgets::{Event, FlexProperties, Measure, Update, Widget},
};
use accesskit::{ActionRequest, Node, NodeId, Role};
use std::{borrow::Cow, cell::RefCell, rc::Rc};

struct SlotState<Message> {
    child: Option<Box<dyn Widget<Message>>>,
    replacement: Option<Box<dyn Widget<Message>>>,
}

pub struct SlotHandle<Message>(Rc<RefCell<SlotState<Message>>>);

impl<Message> Clone for SlotHandle<Message> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<Message> SlotHandle<Message> {
    pub fn new(child: impl Widget<Message> + 'static) -> Self {
        Self(Rc::new(RefCell::new(SlotState {
            child: Some(Box::new(child)),
            replacement: None,
        })))
    }

    pub fn handle_event(&self, event: Event<'_>) -> Update<Message> {
        self.with_child(|child| child.handle_event(event))
    }

    pub fn set_child(&self, child: impl Widget<Message> + 'static) {
        let mut state = self.0.borrow_mut();
        let next_child = Box::new(child);

        if state.child.is_some() {
            state.child = Some(next_child);
        } else {
            // Rebuilds can swap the slot's child from inside the active child's
            // own event handling. Queue the replacement until the callback
            // returns so the slot no longer panics on that re-entrant path.
            state.replacement = Some(next_child);
        }
    }

    pub fn captures_pointer(&self) -> bool {
        self.with_child(|child| child.captures_pointer())
    }

    pub fn set_viewport(&self, viewport: Rect) {
        self.with_child(|child| child.set_viewport(viewport));
    }

    pub fn has_focus(&self) -> bool {
        self.with_child(|child| child.has_focus())
    }

    pub fn clear_focus(&self) -> bool {
        self.with_child(|child| child.clear_focus())
    }

    pub(crate) fn contains_focused_text(&self, position: Point) -> bool {
        self.with_child(|child| child.contains_focused_text(position))
    }

    pub fn focus_first(&self) -> bool {
        self.with_child(|child| child.focus_first())
    }

    pub fn focus_last(&self) -> bool {
        self.with_child(|child| child.focus_last())
    }

    pub fn advance_focus_within(&self, backwards: bool) -> bool {
        self.with_child(|child| child.advance_focus_within(backwards))
    }

    fn with_child<R>(&self, apply: impl FnOnce(&mut dyn Widget<Message>) -> R) -> R {
        let mut child = {
            let mut state = self.0.borrow_mut();
            state.child.take().expect(
                "widget slot child should be present unless the slot is re-entered while a callback is already active",
            )
        };

        let result = apply(child.as_mut());

        let mut state = self.0.borrow_mut();
        state.child = Some(state.replacement.take().unwrap_or(child));
        result
    }
}

pub struct Slot<Message> {
    handle: SlotHandle<Message>,
    group: Option<(Cow<'static, str>, Rect)>,
}

impl<Message> Slot<Message> {
    pub fn new(handle: SlotHandle<Message>) -> Self {
        Self {
            handle,
            group: None,
        }
    }

    /// Expose the mounted child as a named section. An empty child contributes
    /// no group or focus stop, for example when a tab has no sidebar actions.
    pub fn in_accessibility_group(mut self, label: impl Into<Cow<'static, str>>) -> Self {
        self.group = Some((label.into(), Rect::new_empty()));
        self
    }
}

impl<Message> Widget<Message> for Slot<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.handle.with_child(|child| child.handle_event(event))
    }

    fn flex_properties(&self) -> FlexProperties {
        self.handle.with_child(|child| child.flex_properties())
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        let Some((label, bounds)) = &self.group else {
            self.handle
                .with_child(|child| child.append_accessibility(builder, path, nodes));
            return;
        };
        if !is_accessible_rect(*bounds) {
            return;
        }

        let mut children = Vec::new();
        path.push(0);
        self.handle
            .with_child(|child| child.append_accessibility(builder, path, &mut children));
        path.pop();
        if !children.is_empty() {
            let mut group = Node::new(Role::Group);
            group.set_label(label.as_ref());
            group.set_bounds(rect_to_accesskit(*bounds));
            nodes.push(builder.push_node(path, group, children));
        }
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        let path = if self.group.is_some() {
            let Some((&0, rest)) = path.split_first() else {
                return Update::none();
            };
            rest
        } else {
            path
        };
        self.handle
            .with_child(|child| child.handle_accessibility_action(path, request))
    }

    fn captures_pointer(&self) -> bool {
        self.handle.with_child(|child| child.captures_pointer())
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.handle.set_viewport(viewport);
    }

    fn has_focus(&self) -> bool {
        self.handle.with_child(|child| child.has_focus())
    }

    fn clear_focus(&mut self) -> bool {
        self.handle.with_child(|child| child.clear_focus())
    }

    fn focus_first(&mut self) -> bool {
        self.handle.with_child(|child| child.focus_first())
    }

    fn focus_last(&mut self) -> bool {
        self.handle.with_child(|child| child.focus_last())
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.handle
            .with_child(|child| child.advance_focus_within(backwards))
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        self.handle
            .with_child(|child| child.should_dispatch_tab_to_focused_child(backwards))
    }

    fn frame_request(&self) -> FrameRequest {
        self.handle.with_child(|child| child.frame_request())
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> GuiResult<Measure> {
        self.handle
            .with_child(|child| child.measure(fonts, available_width))
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.handle.with_child(|child| child.layout(fonts, rect))?;
        if let Some((_, bounds)) = &mut self.group {
            *bounds = rect;
        }
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, fonts: &FontContext, caret_visible: bool) -> GuiResult<()> {
        self.handle
            .with_child(|child| child.draw(canvas, fonts, caret_visible))
    }

    fn ime_allowed(&self) -> bool {
        self.handle.with_child(|child| child.ime_allowed())
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.handle.with_child(|child| child.ime_cursor_area())
    }

    fn contains_focused_text(&self, position: Point) -> bool {
        self.handle.contains_focused_text(position)
    }

    fn editing(&self) -> Option<EditingContext> {
        self.handle.with_child(|child| child.editing())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.handle.with_child(|child| child.focused_rect())
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.handle.with_child(|child| child.cursor_icon())
    }
}
