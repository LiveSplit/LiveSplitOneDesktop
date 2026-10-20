//! Dropdown model, widget interaction and popup request construction.
//!
//! Native handle interpretation belongs to platform/popup; the runner owns popup
//! windows and focus. Callers keep model and borrowed owner windows on the UI thread.
//! Construction captures caller-supplied styles and does not own preference policy.

pub use crate::style_model::{DropdownColors, DropdownStyle};

use std::{cell::RefCell, rc::Rc};

use crate::FontContext;
use accesskit::{Action, ActionData, ActionRequest, HasPopup, Node, NodeId, Role};
use skia_safe::{Canvas, Paint, Point, Rect};
use winit::{
    cursor::CursorIcon,
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton},
    keyboard::{Key, NamedKey},
};

use crate::{
    AccessibilityBuilder, PopupCommandProducer,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    drawing::draw_round_rect_stroke,
    list_navigation::{RowBoundary, RowDirection, adjacent_row},
    platform::popup::{PopupHandle, popup_owner},
    popup_runtime::PopupSourceId,
    window_surface_screen_position,
};

use super::{
    Widget, WidgetEvent, WidgetMeasure, WidgetUpdate,
    text::{build_paragraph, measure_text},
};

struct DropdownState {
    items: Vec<String>,
    selected: Option<usize>,
}

pub struct DropdownHandle(Rc<RefCell<DropdownState>>);

impl Clone for DropdownHandle {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl DropdownHandle {
    pub fn new<I, S>(items: I, selected: Option<usize>) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let items = items.into_iter().map(Into::into).collect::<Vec<_>>();
        let selected = selected.filter(|index| *index < items.len());
        Self(Rc::new(RefCell::new(DropdownState { items, selected })))
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.0.borrow().selected
    }

    pub fn selected_text(&self) -> Option<String> {
        let state = self.0.borrow();
        state
            .selected
            .and_then(|index| state.items.get(index).cloned())
    }

    pub fn items(&self) -> Vec<String> {
        self.0.borrow().items.clone()
    }

    pub fn set_selected(&self, selected: Option<usize>) -> bool {
        let mut state = self.0.borrow_mut();
        let selected = selected.filter(|index| *index < state.items.len());
        if state.selected == selected {
            return false;
        }
        state.selected = selected;
        true
    }

    pub fn set_items<I, S>(&self, items: I) -> bool
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut state = self.0.borrow_mut();
        let items = items.into_iter().map(Into::into).collect::<Vec<_>>();
        let selected = state.selected.filter(|index| *index < items.len());
        let changed = state.items != items || state.selected != selected;
        state.items = items;
        state.selected = selected;
        changed
    }
}

#[derive(Clone)]
pub(crate) struct DropdownPopupRequest {
    pub style: DropdownStyle,
    pub items: Vec<String>,
    pub selected: Option<usize>,
    pub logical_position: Point,
    pub screen_position: PhysicalPosition<i32>,
    pub logical_width: f64,
    pub native_owner: Option<PopupHandle>,
}

#[derive(Clone, Copy)]
struct DropdownLayout {
    rect: Rect,
    text_rect: Rect,
    indicator_rect: Rect,
}

impl DropdownLayout {
    fn contains(&self, point: Point) -> bool {
        point.x >= self.rect.left
            && point.x <= self.rect.right
            && point.y >= self.rect.top
            && point.y <= self.rect.bottom
    }
}

pub struct DropdownWidget {
    handle: DropdownHandle,
    style: DropdownStyle,
    placeholder: String,
    popup_source_id: PopupSourceId,
    layout: Option<DropdownLayout>,
    cursor_position: Point,
    hovered: bool,
    pressed: bool,
    focused: bool,
    focus_visible: bool,
    // Only the originating consumer owns pending requests; this handle is weak.
    popups: PopupCommandProducer,
}

impl DropdownWidget {
    // UI text belongs to the application, which knows the selected language.
    // Requiring a placeholder prevents new dropdowns from silently inheriting
    // English; callers may explicitly pass an empty string when appropriate.
    /// Captures the supplied style; the caller chooses its appearance.
    /// The placeholder remains caller-provided UI text; popup identity is allocated
    /// after its conversion, so caller code runs before identity allocation.
    /// Retains only a weak clone of the supplied UI-thread popup producer.
    pub fn new_with_style(
        handle: DropdownHandle,
        placeholder: impl Into<String>,
        style: DropdownStyle,
        popups: &PopupCommandProducer,
    ) -> Self {
        Self {
            handle,
            style,
            placeholder: placeholder.into(),
            popup_source_id: PopupSourceId::new(),
            layout: None,
            cursor_position: Point::new(0.0, 0.0),
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            popups: popups.clone(),
        }
    }

    pub fn with_style(mut self, style: DropdownStyle) -> Self {
        self.style = style;
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    fn popup_request(&self, window: &dyn winit::window::Window) -> Option<DropdownPopupRequest> {
        let layout = self.layout?;
        let inner_position = window_surface_screen_position(window);
        let scale_factor = window.scale_factor();
        let logical_position = Point::new(layout.rect.left, layout.rect.bottom);
        let screen_position = PhysicalPosition::new(
            inner_position.x + (logical_position.x as f64 * scale_factor).round() as i32,
            inner_position.y + (logical_position.y as f64 * scale_factor).round() as i32,
        );

        Some(DropdownPopupRequest {
            style: self.style.clone(),
            items: self.handle.items(),
            selected: self.handle.selected_index(),
            logical_position,
            screen_position,
            logical_width: layout.rect.width() as f64,
            native_owner: popup_owner(window),
        })
    }

    fn move_selection(&self, direction: RowDirection) -> bool {
        let next = {
            // Navigation only needs count/selection, not a copy of every label.
            // End the read borrow before publishing through the shared model.
            let state = self.handle.0.borrow();
            adjacent_row(
                state.selected,
                state.items.len(),
                direction,
                RowBoundary::Wrap,
            )
        };
        self.handle.set_selected(next)
    }
}

#[cfg(test)]
mod tests;

impl<Message> Widget<Message> for DropdownWidget {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        match event {
            WidgetEvent::PopupResult(result) => {
                let changed = match result.for_source(&self.popup_source_id) {
                    Some(crate::PopupValue::Dropdown(index)) => {
                        self.handle.set_selected(Some(index))
                    }
                    _ => false,
                };
                WidgetUpdate::redraw_if(changed)
            }
            WidgetEvent::Focused(focused) => {
                let changed = self.focused != focused || (!focused && self.focus_visible);
                self.focused = focused;
                if !focused {
                    self.focus_visible = false;
                }
                self.pressed = false;
                // Opening the native dropdown can transfer focus away from this
                // widget. The popup manager closes it when focus leaves the whole
                // hierarchy; closing here would dismiss it as soon as it opens.
                WidgetUpdate::redraw_if(changed)
            }
            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                self.cursor_position = position;
                let hovered = self.layout.is_some_and(|layout| layout.contains(position));
                let changed = self.hovered != hovered;
                self.hovered = hovered;
                WidgetUpdate::redraw_if(changed)
            }
            WidgetEvent::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                let changed = self.hovered || self.pressed;
                self.hovered = false;
                self.pressed = false;
                WidgetUpdate::redraw_if(changed)
            }
            WidgetEvent::MouseInput {
                state,
                button: MouseButton::Left,
                window,
                ..
            } => {
                let hovered = self
                    .layout
                    .is_some_and(|layout| layout.contains(self.cursor_position));
                match state {
                    ElementState::Pressed => {
                        let changed = self.hovered != hovered
                            || self.pressed != hovered
                            || self.focused != hovered
                            || self.focus_visible;
                        self.hovered = hovered;
                        self.pressed = hovered;
                        self.focused = hovered;
                        self.focus_visible = false;
                        WidgetUpdate::redraw_if(changed)
                    }
                    ElementState::Released => {
                        let activated = self.pressed && hovered;
                        let changed = self.hovered != hovered || self.pressed;
                        self.hovered = hovered;
                        self.pressed = false;

                        if !activated {
                            return WidgetUpdate::redraw_if(changed);
                        }

                        let Some(request) = self.popup_request(window) else {
                            return WidgetUpdate::redraw_if(changed);
                        };

                        if let Err(error) = self.popups.request_dropdown_open(
                            self.popup_source_id.clone(),
                            window.id(),
                            request,
                        ) {
                            eprintln!("Failed to request dropdown: {error}");
                            return WidgetUpdate::redraw_if(changed);
                        }
                        WidgetUpdate::redraw()
                    }
                }
            }
            WidgetEvent::KeyboardInput(event)
                if self.focused && event.state == ElementState::Pressed =>
            {
                match event.logical_key.as_ref() {
                    Key::Named(NamedKey::ArrowDown) => {
                        WidgetUpdate::redraw_if(self.move_selection(RowDirection::Next))
                    }
                    Key::Named(NamedKey::ArrowUp) => {
                        WidgetUpdate::redraw_if(self.move_selection(RowDirection::Previous))
                    }
                    Key::Named(NamedKey::Home) => {
                        let changed = self.handle.set_selected(Some(0));
                        WidgetUpdate::redraw_if(changed)
                    }
                    Key::Named(NamedKey::End) => {
                        let last = self.handle.0.borrow().items.len().checked_sub(1);
                        let changed =
                            last.is_some_and(|index| self.handle.set_selected(Some(index)));
                        WidgetUpdate::redraw_if(changed)
                    }
                    _ => WidgetUpdate::none(),
                }
            }
            _ => WidgetUpdate::none(),
        }
    }

    fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        nodes: &mut Vec<NodeId>,
    ) {
        let Some(layout) = self.layout else {
            return;
        };
        if !is_accessible_rect(layout.rect) {
            return;
        }

        let mut node = Node::new(Role::ComboBox);
        node.set_bounds(rect_to_accesskit(layout.rect));
        node.set_has_popup(HasPopup::Listbox);
        node.set_expanded(false);
        node.add_action(Action::Focus);
        node.add_action(Action::SetValue);

        if let Some(value) = self.handle.selected_text() {
            node.set_value(value.as_str());
        } else if !self.placeholder.is_empty() {
            node.set_placeholder(self.placeholder.as_str());
        }

        let node_id = builder.push_node(path, node, Vec::new());
        if self.focused {
            builder.set_focus(node_id);
        }
        nodes.push(node_id);
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> WidgetUpdate<Message> {
        if !path.is_empty() {
            return WidgetUpdate::none();
        }

        match (&request.action, &request.data) {
            (Action::Focus, _) => {
                let changed = !self.focused || !self.focus_visible || self.pressed;
                self.focused = true;
                self.focus_visible = true;
                self.pressed = false;
                WidgetUpdate::redraw_if(changed)
            }
            (Action::Blur, _) => {
                let changed = self.focused || self.focus_visible || self.pressed;
                self.focused = false;
                self.focus_visible = false;
                self.pressed = false;
                if let Err(error) = self.popups.request_popup_close(&self.popup_source_id) {
                    eprintln!("Failed to request dropdown close: {error}");
                }
                WidgetUpdate::redraw_if(changed)
            }
            (Action::SetValue, Some(ActionData::Value(value))) => {
                let selected = self
                    .handle
                    .items()
                    .iter()
                    .position(|item| item == value.as_ref());
                WidgetUpdate::redraw_if(self.handle.set_selected(selected))
            }
            _ => WidgetUpdate::none(),
        }
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn clear_focus(&mut self) -> bool {
        let changed = self.focused || self.focus_visible || self.pressed;
        self.focused = false;
        self.focus_visible = false;
        self.pressed = false;
        // Containers also clear widget focus on native window blur. As above,
        // popup lifetime belongs to the popup manager, not this focus flag.
        changed
    }

    fn focus_first(&mut self) -> bool {
        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        self.pressed = false;
        changed
    }

    fn focus_last(&mut self) -> bool {
        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        self.pressed = false;
        changed
    }

    fn measure(
        &mut self,
        fonts: &FontContext,
        available_width: f32,
    ) -> crate::GuiResult<WidgetMeasure> {
        let display_text = self
            .handle
            .selected_text()
            .unwrap_or_else(|| self.placeholder.clone());
        let text = measure_text(
            fonts,
            &display_text,
            self.style.font_size,
            self.style.font_families,
            100_000.0,
            false,
            false,
        );
        let width = (text.width
            + self.style.padding_x * 2.0
            + self.style.indicator_gap
            + self.style.indicator_size)
            .max(self.style.min_width)
            .min(available_width.max(0.0));
        let height = (text.height + self.style.padding_y * 2.0).max(self.style.min_height);

        Ok(WidgetMeasure { width, height })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        let indicator_left =
            (rect.right - self.style.padding_x - self.style.indicator_size).max(rect.left);
        let indicator_top = rect.top + ((rect.height() - self.style.indicator_size) * 0.5).max(0.0);
        let indicator_rect = Rect::from_xywh(
            indicator_left,
            indicator_top,
            self.style.indicator_size,
            self.style.indicator_size,
        );
        let text_right = (indicator_rect.left - self.style.indicator_gap).max(rect.left);
        let text_rect = Rect::from_xywh(
            rect.left + self.style.padding_x,
            rect.top,
            (text_right - rect.left - self.style.padding_x).max(0.0),
            rect.height(),
        );
        self.layout = Some(DropdownLayout {
            rect,
            text_rect,
            indicator_rect,
        });
        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.layout
            .filter(|_| self.focused)
            .map(|layout| layout.rect)
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        let Some(layout) = self.layout else {
            return Ok(());
        };

        let fill_color = if self.pressed && self.hovered {
            self.style.colors.pressed_fill
        } else if self.hovered || self.focus_visible {
            self.style.colors.hover_fill
        } else {
            self.style.colors.fill
        };

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(fill_color);
        canvas.draw_round_rect(
            layout.rect,
            self.style.border_radius,
            self.style.border_radius,
            &fill,
        );

        let mut border = Paint::default();
        border.set_anti_alias(true);
        border.set_style(skia_safe::paint::Style::Stroke);
        border.set_stroke_width(if self.focus_visible {
            self.style.focused_border_width
        } else {
            self.style.border_width
        });
        border.set_color(if self.focus_visible {
            self.style.colors.focused_border
        } else {
            self.style.colors.border
        });
        draw_round_rect_stroke(
            canvas,
            layout.rect,
            self.style.border_radius,
            if self.focus_visible {
                self.style.focused_border_width
            } else {
                self.style.border_width
            },
            &border,
        );

        let (display_text, text_color) = if let Some(text) = self.handle.selected_text() {
            (text, self.style.colors.text)
        } else {
            (self.placeholder.clone(), self.style.colors.placeholder)
        };

        let save_count = canvas.save();
        canvas.clip_rect(layout.text_rect, None, true);
        let paragraph = build_paragraph(
            fonts,
            &display_text,
            self.style.font_size,
            self.style.font_families,
            text_color,
            100_000.0,
            false,
            false,
        );
        let text_y = layout.text_rect.top
            + ((layout.text_rect.height() - paragraph.height()) * 0.5).max(0.0);
        paragraph.paint(canvas, Point::new(layout.text_rect.left, text_y));
        canvas.restore_to_count(save_count);

        let center_x = layout.indicator_rect.left + layout.indicator_rect.width() * 0.5;
        let center_y = layout.indicator_rect.top + layout.indicator_rect.height() * 0.5;
        let half_width = layout.indicator_rect.width() * 0.35;
        let half_height = layout.indicator_rect.height() * 0.2;
        let mut indicator = Paint::default();
        indicator.set_anti_alias(true);
        indicator.set_style(skia_safe::paint::Style::Stroke);
        indicator.set_stroke_width(self.style.indicator_stroke_width);
        indicator.set_stroke_cap(skia_safe::paint::Cap::Round);
        indicator.set_color(self.style.colors.indicator);
        canvas.draw_line(
            (center_x - half_width, center_y - half_height),
            (center_x, center_y + half_height),
            &indicator,
        );
        canvas.draw_line(
            (center_x, center_y + half_height),
            (center_x + half_width, center_y - half_height),
            &indicator,
        );

        Ok(())
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self
            .layout
            .is_some_and(|layout| layout.contains(self.cursor_position))
        {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}
