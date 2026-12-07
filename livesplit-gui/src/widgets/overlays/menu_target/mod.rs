//! Focus, accessibility and opening intent for custom-painted context-menu targets.
//!
//! The enclosing widget owns content, measurement and menu policy. It feeds this
//! state every event and paints the focus outline after its content. Callers keep
//! bounds in logical owner coordinates and pass localized names and concrete style.
//! Keyboard context-menu requests carry their owner and open synchronously;
//! accessibility/Enter activation retains an explicit request until a Frame supplies
//! that owner. Nothing opens as a side effect of painting or pointer refresh.

use crate::{
    AccessibilityBuilder, FrameRequest, PopupSourceId, Window,
    accessibility::{context_menu_button, set_popup_expansion},
    graphics::{Canvas, Point, Rect, drawing::draw_control_outline},
    interaction::{
        bindings,
        events::{ElementState, MouseButton},
        press::Click,
    },
    widgets::{ButtonStyle, ContextMenuTrigger, Event, OverlayProducer, PopupMenuHandle, Update},
};
use accesskit::{Action, ActionRequest, NodeId};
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
    click: Click,
    source: PopupSourceId,
    popups: OverlayProducer,
    pending_open: Option<Instant>,
}

/// One input-owned opening intent. Keeping the borrowed native owner here avoids
/// caching a handle beyond event dispatch; the menu runner retains actual owners.
pub struct MenuInvocation<'a> {
    window: &'a Window,
    trigger: ContextMenuTrigger,
}

impl MenuTarget {
    /// Use the same source for menu results, visibility and close requests.
    pub fn new(
        label: impl Into<String>,
        style: ButtonStyle,
        source: PopupSourceId,
        popups: &OverlayProducer,
    ) -> Self {
        Self {
            rect: Rect::new_empty(),
            label: label.into(),
            style,
            focused: false,
            focus_visible: false,
            window_active: true,
            primary_opens: false,
            click: Click::default(),
            source,
            popups: popups.clone(),
            pending_open: None,
        }
    }

    /// A primary-action menu button exposes its actual menu lifetime. A surface
    /// with a secondary context menu keeps its existing interaction semantics.
    pub fn open_on_primary_click(mut self) -> Self {
        self.primary_opens = true;
        self.source.observe_expansion();
        self
    }

    /// Publish after the enclosing widget prepares its entries and result target.
    pub fn open(&self, invocation: MenuInvocation<'_>, menu: &PopupMenuHandle, width: f64) -> bool {
        menu.open_overlay_context_menu(
            invocation.window,
            self.source.clone(),
            invocation.trigger,
            width,
            &self.popups,
        )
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
        self.click.cancel();
        changed
    }

    pub fn clear_focus(&mut self) -> bool {
        let changed = self.focused || self.focus_visible || self.pending_open.is_some();
        self.focused = false;
        self.focus_visible = false;
        self.click.cancel();
        self.pending_open = None;
        changed
    }

    /// Return a redraw flag and opening intent for hosts without keyboard defaults.
    pub fn handle_event<'a>(&mut self, event: &Event<'a>) -> (bool, Option<MenuInvocation<'a>>) {
        let mut update = Update::<()>::none();
        let invocation = self.update(event, &mut update);
        (update.needs_redraw, invocation)
    }

    /// Merge menu interaction into the enclosing widget's update. A held
    /// activation key stays with the menu while the first press awaits a frame.
    pub fn update<'a, M>(
        &mut self,
        event: &Event<'a>,
        update: &mut Update<M>,
    ) -> Option<MenuInvocation<'a>> {
        let mut changed = false;
        let mut activation = None;

        match event {
            Event::Focused(false) => changed = self.clear_focus(),
            Event::WindowFocused(active) => {
                changed = self.focused && self.window_active != *active;
                self.window_active = *active;

                if !active {
                    self.click.cancel();
                    self.pending_open = None;
                }
            }
            Event::CursorLeft => {
                self.click.cancel();
            }
            Event::MouseInput {
                state,
                button,
                position,
                window,
                ..
            } if matches!(button, MouseButton::Left | MouseButton::Right) => {
                let (redraw, trigger) = self.pointer_input(*state, *button, *position);
                changed = redraw;
                activation = trigger.map(|trigger| MenuInvocation { window, trigger });
            }
            Event::ContextMenu { window } if self.focused => {
                // A direct request supersedes an Enter/accessibility request
                // that has not yet received its owner callback.
                self.pending_open = None;
                self.focus_visible = true;
                activation = Some(MenuInvocation {
                    window,
                    trigger: ContextMenuTrigger::Focus(self.rect.center()),
                });
                changed = true;
            }

            Event::KeyboardInput(key) if self.focused && bindings::button_activation(key) => {
                update.key_handled = true;
                if !key.repeat {
                    self.pending_open = Some(Instant::now());
                    self.focus();
                    changed = true;
                }
            }

            Event::Frame { window, .. } if self.pending_open.is_some() => {
                self.pending_open = None;
                activation = Some(MenuInvocation {
                    window,
                    trigger: ContextMenuTrigger::Focus(self.rect.center()),
                });
            }
            _ => {}
        }

        update.needs_redraw |= changed;
        activation
    }

    /// Resolve pointer focus separately from the backend's menu-opening edge.
    /// A release can finish a drag begun in a sibling field; changing focus here
    /// would leave both controls focused and steal that field's next keystroke.
    fn pointer_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: Option<Point>,
    ) -> (bool, Option<ContextMenuTrigger>) {
        let hit = position.is_some_and(|point| self.rect.contains_point_inclusive(point));
        let mut changed = false;

        if state == ElementState::Pressed {
            changed = self.focused != hit || self.focus_visible;
            self.focused = hit;
            self.focus_visible = false;
            self.pending_open = None;
        }

        let opens = if button == MouseButton::Left {
            // A sibling can deliver the release of its own drag here. Only
            // a primary press on this target can open its menu on release.
            self.click
                .input(state, (self.primary_opens && hit).then_some(()))
                .activation
                .is_some()
        } else {
            if state == ElementState::Pressed {
                self.click.cancel();
            }
            hit && bindings::context_menu_mouse_requested(state, button)
        };

        if opens {
            // A pointer invocation supersedes any queued keyboard request.
            self.pending_open = None;
        }

        // Primary activation on an icon is a shortcut to its context menu.
        // Both mouse buttons therefore use the position of the opening event.
        (
            changed,
            position.filter(|_| opens).map(ContextMenuTrigger::Pointer),
        )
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
        let Some(mut node) = context_menu_button(&self.label, self.rect) else {
            return;
        };
        node.add_action(Action::Blur);
        if let Some(expanded) = self.source.expanded() {
            set_popup_expansion(&mut node, expanded, true);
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
            Action::Expand | Action::Collapse if self.primary_opens => {
                let expand = request.action == Action::Expand;
                let changed =
                    self.popups
                        .request_expansion(&self.source, &mut self.pending_open, expand);
                if expand && changed {
                    self.focus();
                }
                changed
            }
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
