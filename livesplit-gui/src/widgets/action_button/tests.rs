//! Windowless menu activation, named control semantics and deadline regressions.

use crate::{
    FrameRequest, PopupCommandQueue,
    theme::Appearance,
    widgets::{
        ActionButton, Button, ButtonData, ButtonEnabledHandle, Event, PopupMenuEntry,
        PopupMenuHandle, Widget,
    },
};
use std::time::Instant;
use winit::{
    event::{ElementState, KeyEvent},
    keyboard::{Key, KeyLocation, NamedKey, NativeKeyCode, PhysicalKey},
};

#[derive(Clone)]
struct Action;

impl ButtonData for Action {
    fn label(&self) -> &str {
        "fixture.menu"
    }
}

fn key(key: Key) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
        logical_key: key,
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text_with_all_modifiers: None,
        key_without_modifiers: Key::Unidentified(winit::keyboard::NativeKey::Unidentified),
    }
}

#[test]
fn keyboard_menu_requests_one_immediate_frame_and_cancels_on_blur_or_disable() {
    for key_value in [Key::Named(NamedKey::Enter), Key::Character(" ".into())] {
        let commands = PopupCommandQueue::new();
        let enabled = ButtonEnabledHandle::new(true);
        let mut button = ActionButton::new(
            Button::with_style(Action, Appearance::Dark.button_style())
                .with_enabled_handle(enabled.clone()),
            ButtonData::label,
            Appearance::Dark.tooltip_style(),
            &commands.producer(),
        )
        .with_menu(
            PopupMenuHandle::new([PopupMenuEntry::action(1, "fixture.first")]),
            crate::PopupSourceId::new(),
            200.0,
        );
        assert!(button.focus_first());
        assert_eq!(button.frame_request(), FrameRequest::default());
        let before = Instant::now();
        let event = key(key_value);
        assert!(
            button
                .handle_event(Event::KeyboardInput(&event))
                .message
                .is_none()
        );
        let pending = button.frame_request();
        assert!(!pending.animation);
        assert!(
            pending
                .deadline
                .is_some_and(|deadline| deadline >= before && deadline <= Instant::now())
        );
        assert!(commands.drain().is_empty());
        assert!(button.handle_event(Event::Focused(false)).needs_redraw);
        assert_eq!(button.frame_request(), FrameRequest::default());
        button.focus_first();
        button.handle_event(Event::KeyboardInput(&event));
        enabled.set(false);
        button.handle_event(Event::PointerPosition {
            position: skia_safe::Point::new(-1.0, -1.0),
        });
        assert_eq!(button.frame_request(), FrameRequest::default());
    }
}

#[test]
fn accessibility_menu_activation_keeps_focus_and_names_the_control() {
    use crate::{AccessibilityBuilder, FontContext};
    use accesskit::{Action as AccessibleAction, ActionRequest, HasPopup, Role, TreeId};
    use skia_safe::{FontMgr, Rect};

    let commands = PopupCommandQueue::new();
    let mut button = ActionButton::new(
        Button::with_style(Action, Appearance::Dark.button_style()),
        ButtonData::label,
        Appearance::Dark.tooltip_style(),
        &commands.producer(),
    )
    .with_menu(
        PopupMenuHandle::new([PopupMenuEntry::action(1, "fixture.first")]),
        crate::PopupSourceId::new(),
        200.0,
    );
    let bounds = Rect::from_wh(160.0, 40.0);
    button
        .layout(&FontContext::new(FontMgr::empty()), bounds)
        .unwrap();
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut nodes = Vec::new();
    button.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let (tree, _) = builder.finish(nodes).into_parts();
    let (id, node) = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Button)
        .unwrap();
    assert_eq!(node.label(), Some("fixture.menu"));
    assert_eq!(node.has_popup(), Some(HasPopup::Menu));
    assert!(node.supports_action(AccessibleAction::ShowContextMenu));

    for action in [AccessibleAction::Click, AccessibleAction::ShowContextMenu] {
        let update = button.handle_accessibility_action(
            &[],
            &ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: *id,
                data: None,
            },
        );
        assert!(update.needs_redraw && update.message.is_none());
        assert!(button.has_focus() && button.frame_request().deadline.is_some());
        button.clear_focus();
        assert_eq!(button.frame_request(), FrameRequest::default());
    }
}
