//! Compact picker widget, UI-thread model handle and popup request construction.
//!
//! Popup editing content and native window lifecycles live elsewhere. Callers keep
//! model and borrowed owner windows on the UI thread; platform/popup interprets handles.
//! Construction captures caller-supplied styles and does not own preference policy.
//! Windowless color values/conversions live below the widget and retain their public
//! re-exports here; shared checkerboard painting belongs to drawing primitives.

use crate::{PopupValue, drawing::draw_checkerboard};
pub use crate::{
    color_model::{ColorValue, PREDEFINED_COLORS, format_hex, hsv_to_rgb, parse_hex, rgb_to_hsv},
    style_model::{ColorPickerColors, ColorPickerStyle},
};
use skia_safe::{RRect, paint};
use winit::window::Window;

use std::{cell::RefCell, rc::Rc};

use crate::FontContext;
use accesskit::{Action, ActionRequest, HasPopup, Node, NodeId, Role};
use skia_safe::{Canvas, Paint, Point, Rect};
use winit::{
    cursor::CursorIcon,
    dpi::PhysicalPosition,
    event::{ElementState, MouseButton},
};

use crate::{
    AccessibilityBuilder, PopupCommandProducer,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    drawing::draw_round_rect_stroke,
    platform::popup::{PopupHandle, popup_owner},
    popup_runtime::PopupSourceId,
    window_surface_screen_position,
};

use crate::widgets::{Widget, WidgetEvent, WidgetMeasure, WidgetUpdate};

struct ColorPickerLayout {
    rect: Rect,
}

impl ColorPickerLayout {
    fn contains(&self, point: Point) -> bool {
        point.x >= self.rect.left
            && point.x <= self.rect.right
            && point.y >= self.rect.top
            && point.y <= self.rect.bottom
    }
}

struct ColorPickerState {
    color: ColorValue,
}

pub struct ColorPickerHandle(Rc<RefCell<ColorPickerState>>);

impl Clone for ColorPickerHandle {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl ColorPickerHandle {
    pub fn new(color: ColorValue) -> Self {
        Self(Rc::new(RefCell::new(ColorPickerState { color })))
    }

    pub fn get(&self) -> ColorValue {
        self.0.borrow().color
    }

    pub fn set(&self, color: ColorValue) -> bool {
        let mut state = self.0.borrow_mut();

        if state.color == color {
            return false;
        }

        state.color = color;
        true
    }
}

#[derive(Clone)]
pub(crate) struct ColorPickerPopupRequest {
    pub color: ColorValue,
    pub style: ColorPickerStyle,
    pub logical_position: Point,
    pub screen_position: PhysicalPosition<i32>,
    pub logical_width: f64,
    pub native_owner: Option<PopupHandle>,
}

pub struct ColorPickerWidget {
    handle: ColorPickerHandle,
    style: ColorPickerStyle,
    popup_source_id: PopupSourceId,
    layout: Option<ColorPickerLayout>,
    cursor_position: Point,
    hovered: bool,
    pressed: bool,
    focused: bool,
    focus_visible: bool,
    accessible_label: String,
    popups: PopupCommandProducer,
}

impl ColorPickerWidget {
    // Require an application-supplied label, just as for visible widget text:
    // a screen reader must not receive a hard-coded English fallback.
    /// Captures the supplied style; the caller chooses its appearance.
    /// The caller supplies localized label text. The constructor does not itself
    /// read or change the shared, live color model; label conversion may run caller code.
    /// Popup identity is allocated before that conversion, which runs last.
    /// Nested picker content uses the supplied weak UI-thread popup producer.
    pub fn new_with_style(
        handle: ColorPickerHandle,
        accessible_label: impl Into<String>,
        style: ColorPickerStyle,
        popups: &PopupCommandProducer,
    ) -> Self {
        Self {
            handle,
            style,
            popup_source_id: PopupSourceId::new(),
            layout: None,
            cursor_position: Point::new(0.0, 0.0),
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            popups: popups.clone(),
            accessible_label: accessible_label.into(),
        }
    }

    pub fn with_style(mut self, style: ColorPickerStyle) -> Self {
        self.style = style;
        self
    }

    pub fn with_accessible_label(mut self, label: impl Into<String>) -> Self {
        self.accessible_label = label.into();
        self
    }

    fn popup_request(&self, window: &dyn Window) -> Option<ColorPickerPopupRequest> {
        let layout = self.layout.as_ref()?;
        let inner_position = window_surface_screen_position(window);
        let scale_factor = window.scale_factor();
        let logical_position = Point::new(
            layout.rect.center_x() - self.style.popup_width * 0.5,
            layout.rect.bottom + 5.0,
        );

        Some(ColorPickerPopupRequest {
            color: self.handle.get(),
            style: self.style.clone(),
            logical_position,
            screen_position: PhysicalPosition::new(
                inner_position.x + (logical_position.x as f64 * scale_factor).round() as i32,
                inner_position.y + (logical_position.y as f64 * scale_factor).round() as i32,
            ),
            logical_width: self.style.popup_width as f64,
            native_owner: popup_owner(window),
        })
    }
}

impl<Message> Widget<Message> for ColorPickerWidget {
    fn handle_event(&mut self, event: WidgetEvent<'_>) -> WidgetUpdate<Message> {
        match event {
            WidgetEvent::PopupResult(result) => {
                let changed = match result.for_source(&self.popup_source_id) {
                    Some(PopupValue::Color(color)) => self.handle.set(color),
                    _ => false,
                };

                WidgetUpdate::redraw_if(changed)
            }
            WidgetEvent::Focused(focused) => {
                let changed =
                    self.focused != focused || (!focused && (self.focus_visible || self.pressed));
                self.focused = focused;

                if !focused {
                    self.focus_visible = false;
                    self.pressed = false;
                }

                WidgetUpdate::redraw_if(changed)
            }

            WidgetEvent::CursorMoved { position, .. }
            | WidgetEvent::PointerPosition { position } => {
                self.cursor_position = position;
                let hovered = self
                    .layout
                    .as_ref()
                    .is_some_and(|layout| layout.contains(position));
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
                    .as_ref()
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

                        if let Err(error) = self.popups.request_color_picker_open(
                            self.popup_source_id.clone(),
                            window.id(),
                            request,
                        ) {
                            eprintln!("Failed to request color picker: {error}");
                            return WidgetUpdate::redraw_if(changed);
                        }

                        WidgetUpdate::redraw()
                    }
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
        let Some(layout) = self.layout.as_ref() else {
            return;
        };

        if !is_accessible_rect(layout.rect) {
            return;
        }

        let mut node = Node::new(Role::Button);
        node.set_bounds(rect_to_accesskit(layout.rect));
        node.set_has_popup(HasPopup::Dialog);
        node.set_value(format_hex(self.handle.get()).as_str());
        node.set_label(self.accessible_label.as_str());
        node.add_action(Action::Click);
        node.add_action(Action::Focus);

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

        match request.action {
            Action::Focus => {
                let changed = !self.focused || !self.focus_visible;
                self.focused = true;
                self.focus_visible = true;
                self.pressed = false;
                WidgetUpdate::redraw_if(changed)
            }
            Action::Blur => {
                let changed = self.focused || self.focus_visible || self.pressed;
                self.focused = false;
                self.focus_visible = false;
                self.pressed = false;
                WidgetUpdate::redraw_if(changed)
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
        _fonts: &FontContext,
        available_width: f32,
    ) -> crate::GuiResult<WidgetMeasure> {
        Ok(WidgetMeasure {
            width: self.style.button_width.min(available_width.max(0.0)),
            height: self.style.button_height,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        self.layout = Some(ColorPickerLayout { rect });
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        _fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        let Some(layout) = self.layout.as_ref() else {
            return Ok(());
        };

        let outer_rect = snap_rect(layout.rect);
        let border_color = if self.pressed && self.hovered {
            self.style.colors.button_pressed_border
        } else if self.focus_visible {
            self.style.colors.button_focus_border
        } else if self.hovered {
            self.style.colors.button_hover_border
        } else {
            self.style.colors.button_border
        };

        let mut outline = Paint::default();
        outline.set_anti_alias(true);
        outline.set_style(paint::Style::Stroke);
        outline.set_stroke_width(1.0);
        outline.set_color(self.style.colors.button_outline);
        draw_round_rect_stroke(
            canvas,
            Rect::from_xywh(
                outer_rect.left - 1.0,
                outer_rect.top - 1.0,
                outer_rect.width() + 2.0,
                outer_rect.height() + 2.0,
            ),
            self.style.button_border_radius + 1.0,
            1.0,
            &outline,
        );

        let mut border = Paint::default();
        border.set_anti_alias(true);
        border.set_color(border_color);
        canvas.draw_round_rect(
            outer_rect,
            self.style.button_border_radius,
            self.style.button_border_radius,
            &border,
        );

        let inner_rect = Rect::from_xywh(
            outer_rect.left + self.style.button_border_width,
            outer_rect.top + self.style.button_border_width,
            (outer_rect.width() - self.style.button_border_width * 2.0).max(0.0),
            (outer_rect.height() - self.style.button_border_width * 2.0).max(0.0),
        );
        let inner_radius =
            (self.style.button_border_radius - self.style.button_border_width).max(0.0);
        let color = self.handle.get();
        let clip_save_count = canvas.save();
        canvas.clip_rrect(
            RRect::new_rect_xy(inner_rect, inner_radius, inner_radius),
            None,
            Some(true),
        );

        if color.a < 1.0 {
            draw_checkerboard(
                canvas,
                inner_rect,
                self.style.checker_size,
                self.style.colors.checker_light,
                self.style.colors.checker_dark,
            );
        }

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(color.to_skia_color());
        canvas.draw_round_rect(inner_rect, inner_radius, inner_radius, &fill);
        canvas.restore_to_count(clip_save_count);
        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.layout
            .as_ref()
            .filter(|_| self.focused)
            .map(|layout| layout.rect)
    }

    fn cursor_icon(&self) -> CursorIcon {
        if self
            .layout
            .as_ref()
            .is_some_and(|layout| layout.contains(self.cursor_position))
        {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        }
    }
}

fn snap_rect(rect: Rect) -> Rect {
    Rect::from_ltrb(
        rect.left.round(),
        rect.top.round(),
        rect.right.round(),
        rect.bottom.round(),
    )
}

#[cfg(test)]
mod tests;
