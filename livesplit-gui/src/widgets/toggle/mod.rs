//! Toggle interaction, accessibility, animation, layout and painting.
//!
//! Callers supply content and style data. Palette policy and the shared style
//! vocabulary live elsewhere; callers keep mutable control state on the UI thread.
//! Construction captures caller-supplied styles and does not own preference policy.

pub use crate::style_model::{ToggleColors, ToggleStyle};
use crate::{
    AccessibilityBuilder, FontContext, FrameRequest,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    drawing::draw_round_rect_stroke,
    widgets::{
        Event, FlexProperties, Measure, Update, Widget,
        text::{build_paragraph, measure_text},
    },
};
use accesskit::{Action, ActionRequest, Node, NodeId, Role, Toggled};
use skia_safe::{Canvas, Color, Paint, Point, Rect, paint};
use std::{cell::RefCell, rc::Rc, time::Instant};
use winit::{
    cursor::CursorIcon,
    event::{ElementState, MouseButton},
    keyboard::{Key, NamedKey},
};

pub struct ToggleHandle(Rc<RefCell<bool>>);

impl Clone for ToggleHandle {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl ToggleHandle {
    pub fn new(value: bool) -> Self {
        Self(Rc::new(RefCell::new(value)))
    }

    pub fn get(&self) -> bool {
        *self.0.borrow()
    }

    pub fn set(&self, value: bool) {
        *self.0.borrow_mut() = value;
    }

    pub fn toggle(&self) -> bool {
        let mut value = self.0.borrow_mut();
        *value = !*value;
        *value
    }
}

#[derive(Clone, Copy)]
struct ToggleLayout {
    rect: Rect,
    track_rect: Rect,
    label_rect: Rect,
}

#[derive(Clone, Copy)]
struct ToggleAnimation {
    started_at: Instant,
    from_progress: f32,
    to_progress: f32,
}

impl ToggleLayout {
    fn contains(&self, point: Point) -> bool {
        point.x >= self.rect.left
            && point.x <= self.rect.right
            && point.y >= self.rect.top
            && point.y <= self.rect.bottom
    }
}

pub struct Toggle<Message = ()> {
    label: String,
    accessibility_label: Option<String>,
    handle: ToggleHandle,
    style: ToggleStyle,
    message: Option<Message>,
    layout: Option<ToggleLayout>,
    cursor_position: Point,
    hovered: bool,
    pressed: bool,
    focused: bool,
    focus_visible: bool,
    visual_progress: f32,
    animation: Option<ToggleAnimation>,
}

impl<Message> Toggle<Message> {
    /// Captures the supplied style; the caller chooses its appearance.
    /// Initial progress follows the shared handle without an entrance animation;
    /// subsequent handle changes use this style's animation duration.
    pub fn new_with_style(
        label: impl Into<String>,
        handle: ToggleHandle,
        style: ToggleStyle,
    ) -> Self {
        let visual_progress = if handle.get() { 1.0 } else { 0.0 };
        Self {
            label: label.into(),
            accessibility_label: None,
            handle,
            style,
            message: None,
            layout: None,
            cursor_position: Point::new(0.0, 0.0),
            hovered: false,
            pressed: false,
            focused: false,
            focus_visible: false,
            visual_progress,
            animation: None,
        }
    }

    pub fn with_style(mut self, style: ToggleStyle) -> Self {
        self.style = style;

        if self.style.animation_duration.is_zero() {
            // A live reduced-motion change must also cancel an already active
            // transition, including its frame demand, before the next paint.
            self.visual_progress = self.target_progress();
            self.animation = None;
        }

        self
    }

    /// Tables may draw the visible label in a separate column. Give the switch
    /// its own accessible name without drawing that text a second time.
    pub fn with_accessibility_label(mut self, label: impl Into<String>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub fn with_message(mut self, message: Message) -> Self {
        self.message = Some(message);
        self
    }

    fn target_progress(&self) -> f32 {
        if self.handle.get() { 1.0 } else { 0.0 }
    }

    fn visual_progress_at(&self, now: Instant) -> f32 {
        let Some(animation) = self.animation else {
            return self.visual_progress;
        };

        let duration = self.style.animation_duration;

        if duration.is_zero() {
            return animation.to_progress;
        }

        let elapsed = now.saturating_duration_since(animation.started_at);
        let t = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0);
        let eased = ease_out_cubic(t);
        animation.from_progress + (animation.to_progress - animation.from_progress) * eased
    }

    fn sync_animation(&mut self, now: Instant) -> bool {
        if let Some(animation) = self.animation {
            let duration = self.style.animation_duration;

            if duration.is_zero() || now.saturating_duration_since(animation.started_at) >= duration
            {
                self.visual_progress = animation.to_progress;
                self.animation = None;
            }
        }

        let target_progress = self.target_progress();

        if self.animation.is_none() && (self.visual_progress - target_progress).abs() > 0.001 {
            // The toggle can change both from direct user interaction and from
            // external state updates that write through the shared handle. The
            // direct interaction paths already start an animation at the moment
            // they flip the handle, but background refreshes only change the
            // handle value. Starting the same animation here makes those
            // externally-driven updates feel consistent with a normal toggle
            // transition instead of snapping the thumb to its new position.
            self.start_animation_to_current_state(now);
            return true;
        }

        false
    }

    fn start_animation_to_current_state(&mut self, now: Instant) {
        let from_progress = self.visual_progress_at(now);
        let to_progress = self.target_progress();
        self.visual_progress = from_progress;

        if self.style.animation_duration.is_zero() || (from_progress - to_progress).abs() <= 0.001 {
            self.visual_progress = to_progress;
            self.animation = None;
            return;
        }

        self.animation = Some(ToggleAnimation {
            started_at: now,
            from_progress,
            to_progress,
        });
    }
}

impl<Message> Widget<Message> for Toggle<Message>
where
    Message: Clone,
{
    fn flex_properties(&self) -> FlexProperties {
        let min_width = if self.label.is_empty() {
            self.style.track_width
        } else {
            self.style.track_width + self.style.label_gap
        };

        FlexProperties {
            shrink: Some(0.0),
            min_width: Some(min_width),
            ..FlexProperties::default()
        }
    }

    fn handle_event(&mut self, event: Event<'_>) -> Update<Message> {
        match event {
            Event::Focused(focused) | Event::WindowFocused(focused) => {
                if !focused {
                    let changed = self.focused || self.focus_visible || self.pressed;
                    self.focused = false;
                    self.focus_visible = false;
                    self.pressed = false;
                    return Update::redraw_if(changed);
                }

                Update::none()
            }
            Event::Frame { now, .. } => {
                let was_animating = self.animation.is_some();
                let changed = self.sync_animation(now);
                Update::redraw_if(was_animating || changed)
            }

            Event::CursorMoved { position, .. } | Event::PointerPosition { position } => {
                self.cursor_position = position;
                let hovered = self.layout.is_some_and(|layout| layout.contains(position));
                let changed = self.hovered != hovered;
                self.hovered = hovered;
                Update::redraw_if(changed)
            }
            Event::CursorLeft => {
                self.cursor_position = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
                let changed = self.hovered || self.pressed;
                self.hovered = false;
                self.pressed = false;
                Update::redraw_if(changed)
            }

            Event::MouseInput {
                state,
                button: MouseButton::Left,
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
                        Update::redraw_if(changed)
                    }
                    ElementState::Released => {
                        let toggled = self.pressed && hovered;
                        let changed = self.hovered != hovered || self.pressed;
                        self.hovered = hovered;
                        self.pressed = false;

                        if toggled {
                            self.handle.toggle();
                            self.start_animation_to_current_state(Instant::now());

                            if let Some(message) = self.message.clone() {
                                Update::redraw_with(message)
                            } else {
                                Update::redraw()
                            }
                        } else {
                            Update::redraw_if(changed)
                        }
                    }
                }
            }

            Event::KeyboardInput(event)
                if self.focused
                    && event.state == ElementState::Pressed
                    && is_activation_key(event.logical_key.as_ref()) =>
            {
                self.handle.toggle();
                self.start_animation_to_current_state(Instant::now());
                self.pressed = false;

                if let Some(message) = self.message.clone() {
                    Update::redraw_with(message)
                } else {
                    Update::redraw()
                }
            }

            _ => Update::none(),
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

        let mut node = Node::new(Role::Switch);
        let label = self.accessibility_label.as_deref().unwrap_or(&self.label);

        if !label.is_empty() {
            node.set_label(label);
        }

        node.set_bounds(rect_to_accesskit(layout.rect));
        node.set_toggled(Toggled::from(self.handle.get()));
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
    ) -> Update<Message> {
        if !path.is_empty() {
            return Update::none();
        }

        match request.action {
            Action::Click => {
                self.handle.toggle();
                self.start_animation_to_current_state(Instant::now());
                self.pressed = false;

                if let Some(message) = self.message.clone() {
                    Update::redraw_with(message)
                } else {
                    Update::redraw()
                }
            }
            Action::Focus => {
                let changed = !self.focused || !self.focus_visible;
                self.focused = true;
                self.focus_visible = true;
                self.pressed = false;
                Update::redraw_if(changed)
            }
            Action::Blur => {
                let changed = self.focused || self.focus_visible || self.pressed;
                self.focused = false;
                self.focus_visible = false;
                self.pressed = false;
                Update::redraw_if(changed)
            }
            _ => Update::none(),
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

    fn frame_request(&self) -> FrameRequest {
        FrameRequest {
            animation: self.animation.is_some(),
            deadline: None,
        }
    }

    fn measure(&mut self, fonts: &FontContext, available_width: f32) -> crate::GuiResult<Measure> {
        let label = measure_text(
            fonts,
            &self.label,
            self.style.font_size,
            self.style.font_families,
            available_width.max(1.0),
            false,
            false,
        );

        let label_gap = if self.label.is_empty() {
            0.0
        } else {
            self.style.label_gap
        };

        Ok(Measure {
            width: (self.style.track_width + label_gap + label.width).min(available_width.max(0.0)),
            height: self.style.track_height.max(label.height),
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> crate::GuiResult<()> {
        let track_y = rect.top + ((rect.height() - self.style.track_height) * 0.5).max(0.0);

        let track_rect = Rect::from_xywh(
            rect.left,
            track_y,
            self.style.track_width,
            self.style.track_height,
        );

        let label_gap = if self.label.is_empty() {
            0.0
        } else {
            self.style.label_gap
        };

        let label_rect = Rect::from_xywh(
            track_rect.right + label_gap,
            rect.top,
            (rect.right - track_rect.right - label_gap).max(0.0),
            rect.height(),
        );

        self.layout = Some(ToggleLayout {
            rect,
            track_rect,
            label_rect,
        });
        Ok(())
    }

    fn draw(
        &mut self,
        canvas: &Canvas,
        fonts: &FontContext,
        _caret_visible: bool,
    ) -> crate::GuiResult<()> {
        let now = Instant::now();
        // The current animation frame already draws the synchronized visual state.
        let _ = self.sync_animation(now);
        let Some(layout) = self.layout else {
            return Ok(());
        };

        let progress = self.visual_progress_at(now);

        let fill_color = lerp_color(
            if self.hovered {
                self.style.colors.track_hover
            } else {
                self.style.colors.track_off
            },
            self.style.colors.track_on,
            progress,
        );

        let mut fill = Paint::default();
        fill.set_anti_alias(true);
        fill.set_color(fill_color);

        canvas.draw_round_rect(
            layout.track_rect,
            layout.track_rect.height() * 0.5,
            layout.track_rect.height() * 0.5,
            &fill,
        );

        let mut border = Paint::default();
        border.set_anti_alias(true);
        border.set_style(paint::Style::Stroke);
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
            layout.track_rect,
            layout.track_rect.height() * 0.5,
            if self.focus_visible {
                self.style.focused_border_width
            } else {
                self.style.border_width
            },
            &border,
        );

        let thumb_diameter = (layout.track_rect.height() - self.style.thumb_inset * 2.0).max(1.0);
        let thumb_min_left = layout.track_rect.left + self.style.thumb_inset;
        let thumb_max_left = layout.track_rect.right - self.style.thumb_inset - thumb_diameter;
        let thumb_left = thumb_min_left + (thumb_max_left - thumb_min_left) * progress;

        let thumb_rect = Rect::from_xywh(
            thumb_left,
            layout.track_rect.top + self.style.thumb_inset,
            thumb_diameter,
            thumb_diameter,
        );

        let mut thumb = Paint::default();
        thumb.set_anti_alias(true);
        thumb.set_color(self.style.colors.thumb);
        canvas.draw_oval(thumb_rect, &thumb);

        if !self.label.is_empty() {
            let paragraph = build_paragraph(
                fonts,
                &self.label,
                self.style.font_size,
                self.style.font_families,
                self.style.colors.label,
                layout.label_rect.width().max(1.0),
                false,
                false,
            );

            let text_y = layout.label_rect.top
                + ((layout.label_rect.height() - paragraph.height()) * 0.5).max(0.0);
            paragraph.paint(canvas, Point::new(layout.label_rect.left, text_y));
        }

        Ok(())
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.layout
            .filter(|_| self.focused)
            .map(|layout| layout.rect)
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

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn lerp_color(from: Color, to: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_argb(
        lerp_channel(from.a(), to.a(), t),
        lerp_channel(from.r(), to.r(), t),
        lerp_channel(from.g(), to.g(), t),
        lerp_channel(from.b(), to.b(), t),
    )
}

fn lerp_channel(from: u8, to: u8, t: f32) -> u8 {
    (from as f32 + (to as f32 - from as f32) * t).round() as u8
}

fn is_activation_key(key: Key<&str>) -> bool {
    matches!(key, Key::Named(NamedKey::Enter) | Key::Character(" "))
}

#[cfg(test)]
mod tests;
