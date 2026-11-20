//! Focus, accessibility and opening intent for custom-painted context-menu targets.
//!
//! The enclosing widget owns content, measurement and menu policy. It feeds this
//! state every event and paints the focus outline after its content. Callers keep
//! bounds in logical owner coordinates and pass localized names and concrete style.
//! Keyboard context-menu requests carry their owner and open synchronously;
//! accessibility/Enter activation retains an explicit request until a Frame supplies
//! that owner. Nothing opens as a side effect of painting or pointer refresh.

use crate::{
    AccessibilityBuilder, FrameRequest, PopupCommandProducer, PopupSourceId, Window,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    drawing::draw_control_outline,
    graphics::{Canvas, Point, Rect},
    input::{ElementState, MouseButton},
    platform::input::{self, popup},
    widgets::{self, ButtonStyle, Event, MenuAnchor, PopupMenuHandle, containers::geometry},
};
use accesskit::{Action, ActionRequest, HasPopup, Node, NodeId, Role};
use std::time::Instant;

#[cfg(test)]
mod tests;

/// Per-widget menu focus. Decorations behind a target must not own independent
/// keyboard focus; the enclosing widget delegates its focus methods to this state.
pub struct MenuTarget {
    rect: Rect,
    label: String,
    style: ButtonStyle,
    focused: bool,
    focus_visible: bool,
    window_active: bool,
    primary_opens: bool,
    pending_open: Option<Instant>,
}

/// One input-owned opening intent. Keeping the borrowed native owner here avoids
/// caching a handle beyond event dispatch; the menu runner retains actual owners.
pub struct MenuInvocation<'a> {
    window: &'a Window,
    anchor: MenuAnchor,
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
            menu.open_from_keyboard(self.window, source, self.anchor, width, producer)
        } else {
            widgets::open_popup_menu(
                self.window,
                source,
                menu.clone(),
                self.anchor,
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
            window_active: true,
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
        self.focused.then(|| {
            if self.focus_visible {
                self.rect
                    .with_outset((self.style.focus_outset, self.style.focus_outset))
            } else {
                self.rect
            }
        })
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
    pub fn handle_event<'a>(&mut self, event: &Event<'a>) -> (bool, Option<MenuInvocation<'a>>) {
        let mut changed = false;
        let mut activation = None;

        match event {
            Event::Focused(false) => changed = self.clear_focus(),
            Event::WindowFocused(active) => {
                changed = self.focused && self.window_active != *active;
                self.window_active = *active;

                if !active {
                    self.pending_open = None;
                }
            }
            Event::MouseInput {
                state,
                button,
                position,
                window,
                ..
            } if matches!(button, MouseButton::Left | MouseButton::Right) => {
                let (redraw, opening_position) = self.pointer_input(*state, *button, *position);
                changed = redraw;
                activation = opening_position.map(|position| MenuInvocation {
                    window,
                    anchor: if *button == MouseButton::Left {
                        MenuAnchor::Below(self.rect)
                    } else {
                        MenuAnchor::At(position)
                    },
                    keyboard: false,
                });
            }
            Event::ContextMenu { window } if self.focused => {
                // A direct request supersedes an Enter/accessibility request
                // that has not yet received its owner callback.
                self.pending_open = None;
                self.focus_visible = true;
                activation = Some(MenuInvocation {
                    window,
                    anchor: MenuAnchor::Below(self.rect),
                    keyboard: true,
                });
                changed = true;
            }

            Event::KeyboardInput(event) if self.focused && popup::opens_from_button(event) => {
                self.pending_open = Some(Instant::now());
                self.focus();
                changed = true;
            }

            Event::Frame { window, .. } if self.pending_open.is_some() => {
                self.pending_open = None;
                activation = Some(MenuInvocation {
                    window,
                    anchor: MenuAnchor::Below(self.rect),
                    keyboard: true,
                });
            }
            _ => {}
        }

        (changed, activation)
    }

    /// Resolve pointer focus separately from the backend's menu-opening edge.
    /// A release can finish a drag begun in a sibling field; changing focus here
    /// would leave both controls focused and steal that field's next keystroke.
    fn pointer_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: Option<Point>,
    ) -> (bool, Option<Point>) {
        let hit = position.is_some_and(|point| geometry::rect_contains(self.rect, point, 0.0));
        let mut changed = false;

        if state == ElementState::Pressed {
            changed = self.focused != hit || self.focus_visible;
            self.focused = hit;
            self.focus_visible = false;
            self.pending_open = None;
        }

        let opens = hit
            && (input::context_menu_mouse_requested(state, button)
                || (self.primary_opens
                    && button == MouseButton::Left
                    && state == ElementState::Pressed));

        if opens {
            // A pointer invocation supersedes any queued keyboard request.
            self.pending_open = None;
        }

        (changed, position.filter(|_| opens))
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
        if !self.focus_visible || !self.window_active {
            return;
        }

        draw_control_outline(
            canvas,
            self.rect
                .with_outset((self.style.focus_outset, self.style.focus_outset)),
            self.style.border_radius,
            self.style.focused_border_width,
            self.style.colors.focused_border,
        );
    }

    /// One immediate owner callback supplies the native window for Enter or an
    /// accessibility action. A redraw alone does not guarantee a Frame event;
    /// the deadline disappears after delivery and never animates an idle target.
    pub fn frame_request(&self) -> crate::FrameRequest {
        FrameRequest::deadline(self.pending_open)
    }
}
