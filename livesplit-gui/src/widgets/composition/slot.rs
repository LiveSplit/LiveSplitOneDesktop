//! Replaceable child-widget storage and forwarding of the widget protocol.
//!
//! The application chooses replacements and processes messages. Keep slot handles
//! and their widget on the same UI thread; native window lifetimes belong elsewhere.

use crate::{
    AccessibilityBuilder, EditingContext, FontContext, FrameRequest, GuiResult, ImeCursorArea,
    graphics::{Canvas, Point, Rect},
    interaction::events::{CursorIcon, ElementState, MouseButton},
    widgets::{
        Event, FlexProperties, Measure, TabStart, Update, Widget,
        containers::child_dispatch::{ChildEventRouter, PressHit},
    },
};
use accesskit::{ActionRequest, NodeId};
use std::{cell::RefCell, mem, rc::Rc, slice};

struct SlotState<Message> {
    child: Option<Box<dyn Widget<Message>>>,
    replacement: Option<Box<dyn Widget<Message>>>,
    // The slot outlives its mounted widget. Its one-child traversal order
    // preserves the boundary when that widget is removed during a rebuild.
    router: ChildEventRouter,
    rect: Rect,
}

impl<Message> SlotState<Message> {
    fn replace(&mut self, next: Box<dyn Widget<Message>>) {
        self.router.child_replaced(0);
        self.child = Some(next);
    }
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
            router: ChildEventRouter::default(),
            rect: Rect::new_empty(),
        })))
    }

    pub fn handle_event(&self, event: Event<'_>) -> Update<Message> {
        if let Event::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Left,
            position,
            ..
        } = event
        {
            let hit = position
                .filter(|&point| self.0.borrow().rect.contains(point))
                .map(|_| PressHit::Child(0));
            return self.with_router(|router, child| {
                router.primary_press(slice::from_mut(child), hit, |children| {
                    children[0].handle_event(event)
                })
            });
        }

        if matches!(event, Event::Focused(false)) {
            self.0.borrow_mut().router.forget_tab_start();
        }

        self.with_child(|child| child.handle_event(event))
    }

    pub fn set_child(&self, child: impl Widget<Message> + 'static) {
        let mut state = self.0.borrow_mut();
        let next_child = Box::new(child);

        if state.child.is_some() {
            state.replace(next_child);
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
        self.0.borrow_mut().router.forget_tab_start();
        self.with_child(|child| child.clear_focus())
    }

    pub(crate) fn contains_focused_text(&self, position: Point) -> bool {
        self.with_child(|child| child.contains_focused_text(position))
    }

    pub fn focus_first(&self) -> bool {
        self.0.borrow_mut().router.forget_tab_start();
        self.with_child(|child| child.focus_first())
    }

    pub fn focus_last(&self) -> bool {
        self.0.borrow_mut().router.forget_tab_start();
        self.with_child(|child| child.focus_last())
    }

    pub fn advance_focus_within(&self, backwards: bool) -> bool {
        self.with_router(|router, child| {
            if router.tab_start().is_some() {
                router.advance_focus_within(slice::from_mut(child), backwards)
            } else {
                child.advance_focus_within(backwards)
            }
        })
    }

    fn with_child<R>(&self, apply: impl FnOnce(&mut dyn Widget<Message>) -> R) -> R {
        self.with_boxed_child(|child| apply(child.as_mut()))
    }

    fn with_router<R>(
        &self,
        apply: impl FnOnce(&mut ChildEventRouter, &mut Box<dyn Widget<Message>>) -> R,
    ) -> R {
        // Restore the press position before with_boxed_child installs a queued
        // replacement. Input callbacks can rebuild their own slot.
        self.with_boxed_child(|child| {
            let mut router = mem::take(&mut self.0.borrow_mut().router);
            let result = apply(&mut router, child);
            self.0.borrow_mut().router = router;
            result
        })
    }

    fn with_boxed_child<R>(&self, apply: impl FnOnce(&mut Box<dyn Widget<Message>>) -> R) -> R {
        let mut child = {
            let mut state = self.0.borrow_mut();
            state.child.take().expect(
                "widget slot child should be present unless the slot is re-entered while a callback is already active",
            )
        };

        let result = apply(&mut child);

        let mut state = self.0.borrow_mut();
        if let Some(next) = state.replacement.take() {
            state.replace(next);
        } else {
            state.child = Some(child);
        }
        result
    }
}

pub struct Slot<Message> {
    handle: SlotHandle<Message>,
}

impl<Message> Slot<Message> {
    pub fn new(handle: SlotHandle<Message>) -> Self {
        Self { handle }
    }
}

impl<Message> Widget<Message> for Slot<Message> {
    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        self.handle.handle_event(event)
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
        self.handle
            .with_child(|child| child.append_accessibility(builder, path, nodes));
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Message> {
        self.handle
            .with_child(|child| child.handle_accessibility_action(path, request))
    }

    fn captures_pointer(&self) -> bool {
        self.handle.with_child(|child| child.captures_pointer())
    }

    fn set_viewport(&mut self, viewport: Rect) {
        self.handle.set_viewport(viewport);
    }

    fn tab_start(&self) -> Option<TabStart> {
        self.handle.0.borrow().router.tab_start()
    }

    fn has_focus(&self) -> bool {
        self.handle.has_focus()
    }

    fn clear_focus(&mut self) -> bool {
        self.handle.clear_focus()
    }

    fn focus_first(&mut self) -> bool {
        self.handle.focus_first()
    }

    fn focus_last(&mut self) -> bool {
        self.handle.focus_last()
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        self.handle.advance_focus_within(backwards)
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
        self.handle.0.borrow_mut().rect = rect;
        self.handle.with_child(|child| child.layout(fonts, rect))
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
