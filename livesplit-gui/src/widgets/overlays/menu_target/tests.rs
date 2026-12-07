//! CPU focus paint and accessible activation for custom menu surfaces.
//! Callers retain content and popup publication; these tests own no native owner.

use crate::{
    FrameRequest,
    appearance::theme::Appearance,
    graphics::{Color, surfaces},
    interaction::bindings,
    widgets::overlays::menu_target::*,
};
use accesskit::{HasPopup, Node, Role, TreeId};
use std::{cell::Cell, rc::Rc};

fn target(style: ButtonStyle) -> MenuTarget {
    MenuTarget::new(
        "fixture.icon",
        style,
        PopupSourceId::new(),
        &crate::PopupCommandQueue::new().producer(),
    )
}

#[test]
fn releasing_a_sibling_drag_over_a_menu_target_does_not_move_focus() {
    let mut target = target(Appearance::Dark.button_style());
    let rect = Rect::from_xywh(4.0, 6.0, 160.0, 160.0);
    target.set_bounds(rect);

    target.pointer_input(ElementState::Pressed, MouseButton::Left, None);

    assert_eq!(
        target.pointer_input(
            ElementState::Released,
            MouseButton::Left,
            Some(rect.center())
        ),
        (false, None)
    );

    assert!(!target.has_focus());

    target.pointer_input(
        ElementState::Pressed,
        MouseButton::Left,
        Some(rect.center()),
    );

    assert!(target.has_focus());

    assert_eq!(
        target.pointer_input(ElementState::Released, MouseButton::Left, None),
        (false, None)
    );

    assert!(target.has_focus());
}

#[test]
fn primary_and_secondary_icon_menus_open_once_at_the_event_position() {
    let mut target = target(Appearance::Dark.button_style()).open_on_primary_click();
    let rect = Rect::from_xywh(4.0, 6.0, 160.0, 160.0);
    target.set_bounds(rect);
    for button in [MouseButton::Left, MouseButton::Right] {
        let mut openings = 0;
        for (state, point) in [
            (ElementState::Pressed, Point::new(13.0, 21.0)),
            (ElementState::Released, Point::new(27.0, 38.0)),
        ] {
            let (_, anchor) = target.pointer_input(state, button, Some(point));
            let opens = if button == MouseButton::Left {
                state == ElementState::Released
            } else {
                bindings::context_menu_mouse_requested(state, button)
            };

            assert_eq!(anchor, opens.then_some(ContextMenuTrigger::Pointer(point)));
            openings += usize::from(anchor.is_some());
            assert!(target.has_focus());
        }
        assert_eq!(openings, 1);
    }
}

#[test]
fn primary_icon_press_can_be_cancelled_by_releasing_elsewhere() {
    let mut target = target(Appearance::Dark.button_style()).open_on_primary_click();
    let rect = Rect::from_wh(32.0, 32.0);
    target.set_bounds(rect);
    let center = rect.center();
    let outside = Point::new(rect.right + rect.width(), rect.center_y());

    for (state, point) in [
        (ElementState::Pressed, center),
        (ElementState::Released, outside),
        (ElementState::Released, center),
    ] {
        assert!(
            target
                .pointer_input(state, MouseButton::Left, Some(point))
                .1
                .is_none()
        );
    }
}

#[test]
fn custom_menu_target_keeps_bounds_and_exposes_named_focus_and_menu_actions() {
    let rect = Rect::from_xywh(4.0, 6.0, 160.0, 160.0);
    let mut target = target(Appearance::Dark.button_style());
    target.set_bounds(rect);
    assert!(!target.has_focus());
    assert!(target.focus());
    assert!(!target.focus());
    assert_eq!(target.focused_rect(), Some(rect));
    let mut builder = AccessibilityBuilder::new("fixture", rect);
    let mut nodes = Vec::new();
    target.append_accessibility(&mut builder, &[2], &mut nodes);
    let (tree, paths) = builder.finish(nodes).into_parts();
    let (id, node) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Button)
        .unwrap();
    assert_eq!(node.label(), Some("fixture.icon"));
    assert!(node.supports_action(Action::Focus) && node.supports_action(Action::ShowContextMenu));
    assert_eq!(paths.get(id).unwrap(), &[2]);

    let request = ActionRequest {
        action: Action::ShowContextMenu,
        target_node: *id,
        target_tree: TreeId::ROOT,
        data: None,
    };

    assert!(target.handle_accessibility_action(&[], &request));
    assert!(target.pending_open.is_some());
    assert!(target.frame_request().deadline.is_some() && !target.frame_request().animation);

    // Layout hover refresh cannot consume an accessibility request or activate.
    assert!(
        target
            .handle_event(&Event::PointerPosition {
                position: rect.center()
            })
            .1
            .is_none()
    );

    assert!(target.pending_open.is_some());
    assert!(target.clear_focus());
    assert!(target.pending_open.is_none() && !target.has_focus());
    assert_eq!(target.frame_request(), FrameRequest::default());
}

#[test]
fn icon_menu_expansion_follows_its_own_popup_lifetime() {
    #[track_caller]
    fn published(target: &MenuTarget) -> (NodeId, Node) {
        let mut builder = AccessibilityBuilder::new("fixture", target.rect);
        let mut nodes = Vec::new();
        target.append_accessibility(&mut builder, &[], &mut nodes);
        builder
            .finish(nodes)
            .into_parts()
            .0
            .nodes
            .into_iter()
            .find(|(_, node)| node.role() == Role::Button)
            .unwrap()
    }

    let queue = crate::PopupCommandQueue::new();
    let source = PopupSourceId::new();
    let icon = |source| {
        let mut target = MenuTarget::new(
            "fixture.icon",
            Appearance::Dark.button_style(),
            source,
            &queue.producer(),
        )
        .open_on_primary_click();
        target.set_bounds(Rect::from_wh(32.0, 32.0));
        target
    };
    let mut target = icon(source.clone());
    let mut sibling = icon(PopupSourceId::new());
    let (id, node) = published(&target);
    assert_eq!(node.has_popup(), Some(HasPopup::Menu));
    assert_eq!(node.is_expanded(), Some(false));
    let request = |action| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: None,
    };
    for action in [Action::Click, Action::ShowContextMenu, Action::Expand] {
        assert!(node.supports_action(action));
        assert!(target.handle_accessibility_action(&[], &request(action)));
        let pending = target.frame_request();
        assert!(pending.deadline.is_some() && target.has_focus());
        assert!(!target.handle_accessibility_action(&[], &request(Action::Expand)));
        assert_eq!(target.frame_request(), pending);
        assert_eq!(published(&target).1.is_expanded(), Some(false));
        assert!(target.handle_accessibility_action(&[], &request(Action::Collapse)));
        assert_eq!(target.frame_request(), FrameRequest::default());
        assert!(queue.drain().is_empty());
    }

    let dirty = Rc::new(Cell::new(false));
    let visible = source.visible(&dirty).unwrap();
    assert_eq!(published(&target).1.is_expanded(), Some(true));
    assert_eq!(published(&sibling).1.is_expanded(), Some(false));
    assert!(!sibling.handle_accessibility_action(&[], &request(Action::Collapse)));
    assert!(!target.handle_accessibility_action(&[], &request(Action::Expand)));
    assert!(queue.drain().is_empty());
    assert!(node.supports_action(Action::Collapse));
    target.handle_accessibility_action(&[], &request(Action::Collapse));
    assert!(matches!(
        queue.drain().as_slice(),
        [crate::popup::PopupCommand::Close { source_id }] if source_id.matches(&source)
    ));
    assert_eq!(published(&target).1.is_expanded(), Some(true));
    dirty.set(false);
    drop(visible);
    assert!(dirty.get());
    assert_eq!(published(&target).1.is_expanded(), Some(false));
    assert!(target.handle_accessibility_action(&[], &request(Action::Expand)));
}

#[test]
fn custom_menu_focus_outline_is_visible_in_both_appearances_and_clears_on_blur() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let mut target = target(appearance.button_style());
        target.set_bounds(Rect::from_xywh(2.0, 2.0, 80.0, 28.0));
        let mut surface = surfaces::raster_n32_premul((84, 32)).unwrap();
        surface.canvas().clear(Color::TRANSPARENT);
        target.draw_focus(surface.canvas());
        let baseline = surface.peek_pixels().unwrap().bytes().unwrap().to_vec();
        target.focus();
        target.draw_focus(surface.canvas());
        assert_ne!(surface.peek_pixels().unwrap().bytes().unwrap(), baseline);
        assert!(target.handle_event(&Event::Focused(false)).0);
        surface.canvas().clear(Color::TRANSPARENT);
        target.draw_focus(surface.canvas());
        assert_eq!(surface.peek_pixels().unwrap().bytes().unwrap(), baseline);
    }
}
