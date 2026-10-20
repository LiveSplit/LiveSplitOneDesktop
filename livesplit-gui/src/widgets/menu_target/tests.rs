//! CPU focus paint and accessible activation for custom menu surfaces.
//! Callers retain content and popup publication; these tests own no native owner.

use crate::{FrameRequest, theme::Appearance, widgets::menu_target::*};
use accesskit::TreeId;
use skia_safe::{Color, surfaces};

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
            .handle_event(&WidgetEvent::PointerPosition {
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
        assert!(target.handle_event(&WidgetEvent::Focused(false)).0);
        surface.canvas().clear(Color::TRANSPARENT);
        target.draw_focus(surface.canvas());
        assert_eq!(surface.peek_pixels().unwrap().bytes().unwrap(), baseline);
    }
}
