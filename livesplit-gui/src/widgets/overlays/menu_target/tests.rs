//! CPU focus paint and accessible activation for custom menu surfaces.
//! Callers retain content and popup publication; these tests own no native owner.

use crate::{
    FrameRequest,
    appearance::theme::Appearance,
    graphics::{Color, surfaces},
    interaction::bindings,
    widgets::overlays::menu_target::*,
};
use accesskit::{Role, TreeId};

#[test]
fn releasing_a_sibling_drag_over_a_menu_target_does_not_move_focus() {
    let mut target = MenuTarget::new("fixture.icon", Appearance::Dark.button_style());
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
    let mut target =
        MenuTarget::new("fixture.icon", Appearance::Dark.button_style()).open_on_primary_click();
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
                state == ElementState::Pressed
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
fn custom_menu_target_keeps_bounds_and_exposes_named_focus_and_menu_actions() {
    let rect = Rect::from_xywh(4.0, 6.0, 160.0, 160.0);
    let mut target = MenuTarget::new("fixture.icon", Appearance::Dark.button_style());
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
fn custom_menu_focus_outline_is_visible_in_both_appearances_and_clears_on_blur() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let mut target = MenuTarget::new("fixture.header", appearance.button_style());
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
