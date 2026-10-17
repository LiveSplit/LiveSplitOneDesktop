//! A two-column table ([`Table`]) of label/value rows with alternating row fills, and
//! its [`TableStyle`].
//!
//! Row heights and cell rectangles are computed by [`super::table_layout`]; event,
//! focus and accessibility routing is shared with the other containers through
//! [`super::child_dispatch`]. Children are stored flat: even indices are labels, odd
//! indices are values.

use accesskit::{ActionRequest, NodeId};
use skia_safe::{Canvas, FontMgr, Rect};
use winit::{
    cursor::CursorIcon,
    keyboard::{Key, ModifiersState, NamedKey},
};

use super::{
    child_dispatch::{
        advance_focus_in_children, append_accessibility_children, clear_focus_in_children,
        dispatch_focus_to_children, dispatch_keyboard_to_focused_child,
        dispatch_mouse_input_to_children, focus_first_in_children, focus_last_in_children,
        handle_tab_key, merge_updates, route_accessibility_action,
        should_dispatch_tab_to_focused_child,
    },
    geometry::inset_rect,
    table_layout::{TableLayoutCache, compute_table_layout, measure_table_row_heights},
    table_style::TableStyle,
};
use crate::{
    AccessibilityBuilder, FrameRequest, GuiResult, ImeCursorArea,
    drawing::draw_rect_stroke,
    widgets::{Widget, WidgetEvent, WidgetMeasure, WidgetUpdate},
};

pub struct Table<Message> {
    style: TableStyle,
    children: Vec<Box<dyn Widget<Message>>>,
    rect: Rect,
    row_rects: Vec<Rect>,
    layout_cache: TableLayoutCache,
    modifiers: ModifiersState,
}

impl<Message> Table<Message> {
    pub fn new() -> Self {
        Self::with_style(TableStyle::default())
    }

    pub fn with_style(style: TableStyle) -> Self {
        Self {
            style,
            children: Vec::new(),
            rect: Rect::new_empty(),
            row_rects: Vec::new(),
            layout_cache: TableLayoutCache::default(),
            modifiers: ModifiersState::default(),
        }
    }

    pub fn push_row<L, R>(mut self, label: L, value: R) -> Self
    where
        L: Widget<Message> + 'static,
        R: Widget<Message> + 'static,
    {
        self = self.push_row_boxed(Box::new(label), Box::new(value));
        self
    }

    pub fn push_row_boxed(
        mut self,
        label: Box<dyn Widget<Message>>,
        value: Box<dyn Widget<Message>>,
    ) -> Self {
        self.children.push(label);
        self.children.push(value);
        self
    }
}

impl<Message> Default for Table<Message> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Message> Widget<Message> for Table<Message> {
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
        let row_heights = measure_table_row_heights(
            &mut self.children,
            font_manager,
            available_width,
            &self.style,
        )?;

        Ok(WidgetMeasure {
            width: available_width.max(0.0),
            height: row_heights.into_iter().sum(),
        })
    }

    fn layout(&mut self, font_manager: &FontMgr, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        let (row_rects, child_rects) = compute_table_layout(
            &mut self.layout_cache,
            &mut self.children,
            font_manager,
            rect,
            &self.style,
        )?;
        self.row_rects = row_rects;

        for (index, child_rect) in child_rects.into_iter().enumerate() {
            let padding = if index % 2 == 0 {
                self.style.left_cell_padding
            } else {
                self.style.right_cell_padding
            };
            self.children[index].layout(font_manager, inset_rect(child_rect, padding))?;
        }

        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        font_manager: &FontMgr,
        caret_visible: bool,
    ) -> GuiResult<()> {
        for (row_index, row_rect) in self.row_rects.iter().enumerate() {
            let mut fill = skia_safe::Paint::default();
            fill.set_anti_alias(true);
            fill.set_color(if row_index % 2 == 0 {
                self.style.odd_fill
            } else {
                self.style.even_fill
            });
            canvas.draw_rect(*row_rect, &fill);
        }

        for child in &mut self.children {
            child.draw(canvas, font_manager, caret_visible)?;
        }

        let mut border = skia_safe::Paint::default();
        border.set_anti_alias(true);
        border.set_style(skia_safe::paint::Style::Stroke);
        border.set_stroke_width(self.style.border_width);
        border.set_color(self.style.border);
        draw_rect_stroke(canvas, self.rect, self.style.border_width, &border);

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
