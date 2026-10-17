//! Event, focus and accessibility routing shared by the multi-child containers
//! ([`super::column::Column`], [`super::row::Row`], [`super::table::Table`],
//! [`super::wrap::Wrap`]).
//!
//! Routing helpers borrow child slices; [`merge_updates`] combines updates in
//! iteration order, preserving the first message. Containers remain responsible for
//! choosing the appropriate routing policy.

use accesskit::{Action, ActionRequest, NodeId};
use winit::event::MouseButton;

use crate::{
    AccessibilityBuilder,
    widgets::{Widget, WidgetEvent, WidgetUpdate},
};

pub(super) fn merge_updates<Message>(
    updates: impl IntoIterator<Item = WidgetUpdate<Message>>,
) -> WidgetUpdate<Message> {
    let mut needs_redraw = false;
    let mut message = None;

    for update in updates {
        needs_redraw |= update.needs_redraw;
        if message.is_none() {
            message = update.message;
        }
    }

    WidgetUpdate {
        needs_redraw,
        message,
    }
}

pub(super) fn append_accessibility_children<Message>(
    children: &[Box<dyn Widget<Message>>],
    builder: &mut AccessibilityBuilder,
    path: &mut Vec<usize>,
    nodes: &mut Vec<NodeId>,
) {
    for (index, child) in children.iter().enumerate() {
        path.push(index);
        child.append_accessibility(builder, path, nodes);
        path.pop();
    }
}

pub(super) fn route_accessibility_action<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    path: &[usize],
    request: &ActionRequest,
) -> WidgetUpdate<Message> {
    let Some((&index, rest)) = path.split_first() else {
        return WidgetUpdate::none();
    };
    if request.action == Action::Focus {
        for (child_index, child) in children.iter_mut().enumerate() {
            if child_index != index {
                let _ = child.clear_focus();
            }
        }
    }

    let Some(child) = children.get_mut(index) else {
        return WidgetUpdate::none();
    };
    child.handle_accessibility_action(rest, request)
}

pub(super) fn dispatch_keyboard_to_focused_child<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    event: WidgetEvent<'_>,
) -> WidgetUpdate<Message> {
    for child in children {
        if child.has_focus() {
            return child.handle_event(event);
        }
    }
    WidgetUpdate::none()
}

pub(super) fn dispatch_mouse_input_to_children<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    event: WidgetEvent<'_>,
    state: winit::event::ElementState,
    button: MouseButton,
) -> WidgetUpdate<Message> {
    let cleared_focus = state == winit::event::ElementState::Pressed
        && button == MouseButton::Left
        && clear_focus_in_children(children);

    let mut update = merge_updates(
        children
            .iter_mut()
            .map(|child| child.handle_event(event.clone())),
    );
    update.needs_redraw |= cleared_focus;
    update
}

pub(super) fn dispatch_focus_to_children<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    focused: bool,
) -> bool {
    if focused {
        false
    } else {
        clear_focus_in_children(children)
    }
}

pub(super) fn clear_focus_in_children<Message>(children: &mut [Box<dyn Widget<Message>>]) -> bool {
    let mut changed = false;
    for child in children {
        if child.has_focus() {
            changed |= child.clear_focus();
        }
    }
    changed
}

pub(super) fn focus_first_in_children<Message>(children: &mut [Box<dyn Widget<Message>>]) -> bool {
    for child in children {
        if child.focus_first() {
            return true;
        }
    }
    false
}

pub(super) fn focus_last_in_children<Message>(children: &mut [Box<dyn Widget<Message>>]) -> bool {
    for child in children.iter_mut().rev() {
        if child.focus_last() {
            return true;
        }
    }
    false
}

fn advance_focus<Message>(children: &mut [Box<dyn Widget<Message>>], backwards: bool) -> bool {
    if advance_focus_in_children(children, backwards) {
        return true;
    }

    if backwards {
        focus_last_in_children(children)
    } else {
        focus_first_in_children(children)
    }
}

pub(super) fn advance_focus_in_children<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    backwards: bool,
) -> bool {
    if children.is_empty() {
        return false;
    }

    let focused_index = children.iter().position(|child| child.has_focus());
    if let Some(index) = focused_index {
        if children[index].advance_focus_within(backwards) {
            return true;
        }

        if backwards {
            for child in children[..index].iter_mut().rev() {
                if child.focus_last() {
                    return true;
                }
            }
        } else {
            for child in &mut children[index + 1..] {
                if child.focus_first() {
                    return true;
                }
            }
        }

        return false;
    }

    false
}

pub(super) fn should_dispatch_tab_to_focused_child<Message>(
    children: &[Box<dyn Widget<Message>>],
    backwards: bool,
) -> bool {
    children
        .iter()
        .find(|child| child.has_focus())
        .is_some_and(|child| child.should_dispatch_tab_to_focused_child(backwards))
}

pub(super) fn handle_tab_key<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    event: WidgetEvent<'_>,
    backwards: bool,
) -> WidgetUpdate<Message> {
    if should_dispatch_tab_to_focused_child(children, backwards) {
        dispatch_keyboard_to_focused_child(children, event)
    } else {
        WidgetUpdate::redraw_if(advance_focus(children, backwards))
    }
}
