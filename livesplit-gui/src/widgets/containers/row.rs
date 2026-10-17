//! A horizontal flex container that lays its children out left to right.
//!
//! Child rectangles come from [`super::flex_layout`]. The container retains
//! measurement, event selection and aggregation, using [`super::child_dispatch`] for
//! shared routing operations.

use accesskit::{ActionRequest, NodeId};
use skia_safe::{Canvas, FontMgr, Rect};
use winit::{
    cursor::CursorIcon,
    keyboard::{Key, ModifiersState, NamedKey},
};

use super::{
    align::VerticalAlign,
    child_dispatch::{
        advance_focus_in_children, append_accessibility_children, clear_focus_in_children,
        dispatch_focus_to_children, dispatch_keyboard_to_focused_child,
        dispatch_mouse_input_to_children, focus_first_in_children, focus_last_in_children,
        handle_tab_key, merge_updates, route_accessibility_action,
        should_dispatch_tab_to_focused_child,
    },
    flex_layout::{FlexKind, FlexLayoutCache, compute_flex_child_rects},
};
use crate::{
    AccessibilityBuilder, FrameRequest, GuiResult, ImeCursorArea,
    widgets::{Widget, WidgetEvent, WidgetMeasure, WidgetUpdate},
};

pub struct Row<Message> {
    children: Vec<Box<dyn Widget<Message>>>,
    spacing: f32,
    vertical_align: VerticalAlign,
    rect: Rect,
    layout_cache: FlexLayoutCache,
    modifiers: ModifiersState,
}

impl<Message> Default for Row<Message> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Message> Row<Message> {
    pub fn new() -> Self {
        Self {
            children: Vec::new(),
            spacing: 0.0,
            vertical_align: VerticalAlign::Center,
            rect: Rect::new_empty(),
            layout_cache: FlexLayoutCache::default(),
            modifiers: ModifiersState::default(),
        }
    }

    pub fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    pub fn vertical_align(mut self, vertical_align: VerticalAlign) -> Self {
        self.vertical_align = vertical_align;
        self
    }

    pub fn push<W>(mut self, child: W) -> Self
    where
        W: Widget<Message> + 'static,
    {
        self.children.push(Box::new(child));
        self
    }
}

impl<Message> Widget<Message> for Row<Message> {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        match &event {
            WidgetEvent::ModifiersChanged(modifiers) => {
                self.modifiers = *modifiers;
                merge_updates(
                    self.children
                        .iter_mut()
                        .map(|child| child.handle_event(event.clone())),
                )
            }
            WidgetEvent::KeyboardInput(key_event)
                if key_event.state == winit::event::ElementState::Pressed
                    && matches!(key_event.logical_key.as_ref(), Key::Named(NamedKey::Tab)) =>
            {
                handle_tab_key(
                    &mut self.children,
                    event,
                    self.modifiers.contains(ModifiersState::SHIFT),
                )
            }
            WidgetEvent::KeyboardInput(_) => {
                dispatch_keyboard_to_focused_child(&mut self.children, event)
            }
            WidgetEvent::MouseInput { state, button, .. } => {
                dispatch_mouse_input_to_children(&mut self.children, event.clone(), *state, *button)
            }
            WidgetEvent::Focused(focused) => {
                WidgetUpdate::redraw_if(dispatch_focus_to_children(&mut self.children, *focused))
            }
            _ => merge_updates(
                self.children
                    .iter_mut()
                    .map(|child| child.handle_event(event.clone())),
            ),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        append_accessibility_children(&self.children, builder, path, nodes);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<Message> {
        route_accessibility_action(&mut self.children, path, request)
    }

    fn has_focus(&self) -> bool {
        self.children.iter().any(|child| child.has_focus())
    }

    fn clear_focus(&mut self) -> bool {
        clear_focus_in_children(&mut self.children)
    }

    fn focus_first(&mut self) -> bool {
        focus_first_in_children(&mut self.children)
    }

    fn focus_last(&mut self) -> bool {
        focus_last_in_children(&mut self.children)
    }

    fn advance_focus_within(&mut self, backwards: bool) -> bool {
        advance_focus_in_children(&mut self.children, backwards)
    }

    fn should_dispatch_tab_to_focused_child(&self, backwards: bool) -> bool {
        should_dispatch_tab_to_focused_child(&self.children, backwards)
    }

    fn frame_request(&self) -> FrameRequest {
        self.children
            .iter()
            .map(|child| child.frame_request())
            .fold(FrameRequest::default(), FrameRequest::merge)
    }

    fn measure(
        &mut self,
        font_manager: &FontMgr,
        available_width: f32,
    ) -> GuiResult<WidgetMeasure> {
        let available_width = available_width.max(0.0);
        let child_rects = compute_flex_child_rects(
            &mut self.layout_cache,
            &mut self.children,
            font_manager,
            Rect::from_xywh(0.0, 0.0, available_width, 10_000.0),
            FlexKind::Row {
                spacing: self.spacing,
                vertical_align: self.vertical_align,
            },
        )?;

        let width = child_rects
            .iter()
            .fold(0.0_f32, |max_width, rect| max_width.max(rect.right));
        let max_height = child_rects
            .iter()
            .fold(0.0_f32, |max_height, rect| max_height.max(rect.height()));

        Ok(WidgetMeasure {
            width: width.min(available_width),
            height: max_height,
        })
    }

    fn layout(&mut self, font_manager: &FontMgr, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let child_rects = compute_flex_child_rects(
            &mut self.layout_cache,
            &mut self.children,
            font_manager,
            rect,
            FlexKind::Row {
                spacing: self.spacing,
                vertical_align: self.vertical_align,
            },
        )?;

        for (child, child_rect) in self.children.iter_mut().zip(child_rects) {
            child.layout(font_manager, child_rect)?;
        }

        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        caret_visible: bool,
    ) -> GuiResult<()> {
        for child in &mut self.children {
            child.draw(canvas, font_manager, caret_visible)?;
        }
        Ok(())
    }

    fn ime_allowed(&self) -> bool {
        self.children.iter().any(|child| child.ime_allowed())
    }

    fn ime_cursor_area(&self) -> Option<ImeCursorArea> {
        self.children
            .iter()
            .find_map(|child| child.ime_cursor_area())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.children.iter().find_map(|child| child.focused_rect())
    }

    fn cursor_icon(&self) -> CursorIcon {
        self.children
            .iter()
            .find_map(|child| {
                let icon = child.cursor_icon();
                (icon != CursorIcon::Default).then_some(icon)
            })
            .unwrap_or(CursorIcon::Default)
    }
}
