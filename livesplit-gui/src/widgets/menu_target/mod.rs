//! Focus, accessibility and opening intent for custom-painted context-menu targets.
//!
//! The enclosing widget owns content, measurement and menu policy. It feeds this
//! state every event and paints the focus outline after its content. Callers keep
//! bounds in logical owner coordinates and pass localized names and concrete style.
//! Keyboard context-menu requests carry their owner and open synchronously;
//! accessibility/Enter activation retains an explicit request until a Frame supplies
//! that owner. Nothing opens as a side effect of painting or pointer refresh.

use crate::{FrameRequest, widgets::containers::geometry};
use accesskit::{Action, ActionRequest, HasPopup, Node, NodeId, Role};
use skia_safe::{Canvas, Paint, Point, Rect, paint as skia_safe_paint};
use winit::{
    event::{ElementState, MouseButton},
    keyboard::{Key, NamedKey},
    window::Window,
};

use crate::widgets::{ButtonStyle, PopupMenuHandle, WidgetEvent};
use std::time::Instant;

#[cfg(test)]
mod tests;
use crate::{
    AccessibilityBuilder, PopupCommandProducer, PopupSourceId,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    drawing::draw_round_rect_stroke,
};

/// Per-widget menu focus. Decorations behind a target must not own independent
/// keyboard focus; the enclosing widget delegates its focus methods to this state.
pub struct MenuTarget {
    rect: Rect,
    label: String,
    style: ButtonStyle,
    focused: bool,
    focus_visible: bool,
    primary_opens: bool,
    pending_open: Option<Instant>,
}

/// One input-owned opening intent. Keeping the borrowed native owner here avoids
/// caching a handle beyond event dispatch; the menu runner retains actual owners.
pub struct MenuInvocation<'a> {
    window: &'a dyn Window,
    position: skia_safe::Point,
    keyboard: bool,
}

impl MenuInvocation<'_> {
    /// Publish after the enclosing widget prepares its menu model/target identity.
    pub fn open(
        self,
        menu: &PopupMenuHandle,
        source: PopupSourceId,
        width: f64,
        producer: &PopupCommandProducer,
    ) -> bool {
        if self.keyboard {
            menu.open_from_keyboard(self.window, source, self.position, width, producer)
        } else {
            super::open_popup_menu(
                self.window,
                source,
                menu.clone(),
                self.position,
                width,
                producer,
            )
        }
    }
}

impl MenuTarget {
    pub fn new(label: impl Into<String>, style: ButtonStyle) -> Self {
        Self {
            rect: Rect::new_empty(),
            label: label.into(),
            style,
            focused: false,
            focus_visible: false,
            primary_opens: false,
            pending_open: None,
        }
    }

    /// Use for an icon/card whose primary click already opens the same menu.
    pub fn open_on_primary_click(mut self) -> Self {
        self.primary_opens = true;
        self
    }

    pub fn set_bounds(&mut self, rect: Rect) {
        self.rect = rect;
    }

    pub fn has_focus(&self) -> bool {
        self.focused
    }

    pub fn focused_rect(&self) -> Option<Rect> {
        self.focused.then_some(self.rect)
    }

    pub fn focus(&mut self) -> bool {
        let changed = !self.focused || !self.focus_visible;
        self.focused = true;
        self.focus_visible = true;
        changed
    }

    pub fn clear_focus(&mut self) -> bool {
        let changed = self.focused || self.focus_visible || self.pending_open.is_some();
        self.focused = false;
        self.focus_visible = false;
        self.pending_open = None;
        changed
    }

    /// Return a redraw flag and optional opening intent. Pointer refresh cannot
    /// select/open anything, and unfocused keyboard requests have no effect.
    pub fn handle_event<'a>(
        &mut self,
        event: &WidgetEvent<'a>,
    ) -> (bool, Option<MenuInvocation<'a>>) {
        let mut changed = false;
        let mut activation = None;

        match event {
            WidgetEvent::Focused(false) => changed = self.clear_focus(),
            WidgetEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                position,
                window,
            } if matches!(button, MouseButton::Left | MouseButton::Right) => {
                let hit =
                    position.is_some_and(|point| geometry::rect_contains(self.rect, point, 0.0));
                changed = self.focused != hit || self.focus_visible;
                self.focused = hit;
                self.focus_visible = false;
                self.pending_open = None;

                if hit && (*button == MouseButton::Right || self.primary_opens) {
                    activation = position.map(|position| MenuInvocation {
                        window: *window,
                        position,
                        keyboard: false,
                    });
                }
            }
            WidgetEvent::ContextMenu { window } if self.focused => {
                // A direct request supersedes an Enter/accessibility request
                // that has not yet received its owner callback.
                self.pending_open = None;
                self.focus_visible = true;
                activation = Some(MenuInvocation {
                    window: *window,
                    position: Point::new(self.rect.left, self.rect.bottom),
                    keyboard: true,
                });
                changed = true;
            }

            WidgetEvent::KeyboardInput(event)
                if self.focused
                    && event.state == ElementState::Pressed
                    && !event.repeat
                    && matches!(
                        event.logical_key.as_ref(),
                        Key::Named(NamedKey::Enter) | Key::Character(" ")
                    ) =>
            {
                self.pending_open = Some(Instant::now());
                self.focus();
                changed = true;
            }
            WidgetEvent::Frame { window, .. } if self.pending_open.is_some() => {
                self.pending_open = None;
                activation = Some(MenuInvocation {
                    window: *window,
                    position: Point::new(self.rect.left, self.rect.bottom),
                    keyboard: true,
                });
            }
            _ => {}
        }
        (changed, activation)
    }

    pub fn append_accessibility(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &[usize],
        nodes: &mut Vec<NodeId>,
    ) {
        self.append_accessibility_with_children(builder, path, nodes, Vec::new());
    }

    /// Preserve decorative content descriptions beneath the menu button. Child
    /// paths must be distinct from the target path and have no independent focus.
    pub fn append_accessibility_with_children(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &[usize],
        nodes: &mut Vec<NodeId>,
        children: Vec<NodeId>,
    ) {
        if !is_accessible_rect(self.rect) {
            return;
        }

        let mut node = Node::new(Role::Button);
        node.set_label(self.label.as_str());
        node.set_bounds(rect_to_accesskit(self.rect));
        node.set_has_popup(HasPopup::Menu);

        for action in [
            Action::Focus,
            Action::Blur,
            Action::Click,
            Action::ShowContextMenu,
        ] {
            node.add_action(action);
        }

        let node_id = builder.push_node(path, node, children);

        if self.focused {
            builder.set_focus(node_id);
        }

        nodes.push(node_id);
    }

    pub fn handle_accessibility_action(&mut self, path: &[usize], request: &ActionRequest) -> bool {
        if !path.is_empty() {
            return false;
        }

        match request.action {
            Action::Focus => self.focus(),
            Action::Blur => self.clear_focus(),
            Action::Click | Action::ShowContextMenu => {
                self.focus();
                self.pending_open = Some(Instant::now());
                true
            }
            _ => false,
        }
    }

    /// Overlay the supplied button focus treatment without changing content size,
    /// padding, opacity or its unfocused paint.
    pub fn draw_focus(&self, canvas: &Canvas) {
        if !self.focus_visible {
            return;
        }

        let mut paint = Paint::default();
        paint.set_color(self.style.colors.focused_border);
        paint.set_anti_alias(true);
        paint.set_style(skia_safe_paint::Style::Stroke);
        paint.set_stroke_width(self.style.focused_border_width);
        draw_round_rect_stroke(
            canvas,
            self.rect,
            self.style.border_radius,
            self.style.focused_border_width,
            &paint,
        );
    }

    /// One immediate owner callback supplies the native window for Enter or an
    /// accessibility action. A redraw alone does not guarantee a Frame event;
    /// the deadline disappears after delivery and never animates an idle target.
    pub fn frame_request(&self) -> crate::FrameRequest {
        FrameRequest::deadline(self.pending_open)
    }
}
