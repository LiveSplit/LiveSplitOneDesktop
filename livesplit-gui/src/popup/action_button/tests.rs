//! Windowless menu activation, named control semantics and deadline regressions.

use crate::{
    FontContext, FrameRequest, PopupCommandQueue, PopupSourceId,
    appearance::theme::Appearance,
    graphics::{Point, Rect, icons::PLUS_ICON, text::FontMgr},
    interaction::events::{ElementState, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey},
    widgets::{
        ActionButton, Button, ButtonData, ButtonEnabledHandle, Event, IconStyle, PanelReturn,
        PopupMenuEntry, PopupMenuHandle, Widget,
    },
};
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Action;

impl ButtonData for Action {
    fn label(&self) -> &str {
        "fixture.menu"
    }
}

#[test]
fn returning_from_a_modal_waits_for_layout_and_arms_one_frame() {
    use accesskit::{Action as AccessibleAction, ActionRequest, NodeId, TreeId};

    let commands = PopupCommandQueue::new();
    let appearance = Appearance::Light;
    let return_to = PanelReturn::default();
    let source = PopupSourceId::new();
    let mut button = ActionButton::new(
        Button::with_style(Action, appearance.button_style()),
        ButtonData::label,
        appearance.tooltip_style(),
        &commands.producer(),
    )
    .with_panel_return(source.clone(), Some(return_to.clone()), |_, _, _, _| Ok(()));

    return_to.request();
    return_to.request();
    assert_eq!(button.frame_request(), FrameRequest::default());
    assert!(!button.take_panel_return());
    let fonts = FontContext::new(FontMgr::new());
    button.layout(&fonts, Rect::from_wh(160.0, 40.0)).unwrap();
    // Modal focus notifications may arrive after the answer. Only keyboard
    // activation belongs to the focus that was lost.
    button.handle_event(Event::WindowFocused(false));
    button.clear_focus();
    assert!(button.frame_request().deadline.is_some());
    assert!(button.take_panel_return());
    assert!(!button.take_panel_return());
    assert_eq!(button.frame_request(), FrameRequest::default());

    // An explicit collapse cancels a requested return, whereas losing focus
    // to the modal above must leave that return intact.
    let collapse = ActionRequest {
        action: AccessibleAction::Collapse,
        target_node: NodeId(1),
        target_tree: TreeId::ROOT,
        data: None,
    };
    return_to.request();
    assert!(
        button
            .handle_accessibility_action(&[], &collapse)
            .needs_redraw
    );
    assert_eq!(button.frame_request(), FrameRequest::default());
    assert!(commands.drain().is_empty());

    let opening = source.visible(&Default::default()).unwrap();
    button.handle_accessibility_action(&[], &collapse);
    assert!(matches!(commands.drain().as_slice(),
        [crate::popup::PopupCommand::Close { source_id }] if source_id.matches(&source)));
    drop(opening);
}

#[test]
fn icons_identify_actions_immediately_while_text_buttons_keep_the_help_delay() {
    let commands = PopupCommandQueue::new();
    // Inject a non-default interval so paint appearance cannot accidentally
    // substitute a platform constant for this runtime's observation.
    const HELP_DELAY: Duration = Duration::from_millis(650);
    commands.set_tooltip_delay(HELP_DELAY);
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [Appearance::Dark, Appearance::Light] {
        for icon in [false, true] {
            let mut button = ActionButton::new(
                Button::with_style(Action, appearance.button_style()),
                ButtonData::label,
                appearance.tooltip_style(),
                &commands.producer(),
            );

            if icon {
                button = button
                    .with_icon(&PLUS_ICON, |_, _| IconStyle::default())
                    .unwrap();
            }

            button.measure(&fonts, 160.0).unwrap();
            button.layout(&fonts, Rect::from_wh(160.0, 40.0)).unwrap();
            let before = Instant::now();
            button.handle_event(Event::PointerPosition {
                position: Point::new(20.0, 20.0),
            });
            let after = Instant::now();
            let request = button.frame_request();
            let deadline = request.deadline.unwrap();
            assert!(!request.animation);

            if icon {
                assert!(deadline >= before && deadline <= after);
            } else {
                assert!(deadline >= before + HELP_DELAY && deadline <= after + HELP_DELAY);
            }

            button.handle_event(Event::PointerPosition {
                position: Point::new(30.0, 20.0),
            });
            assert_eq!(button.frame_request().deadline, Some(deadline));
            button.handle_event(Event::CursorLeft);
            assert_eq!(button.frame_request(), FrameRequest::default());
        }
    }
}

fn key(key: Key) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        logical_key: key,
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text_with_all_modifiers: None,
        key_without_modifiers: Key::Unidentified,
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
        let event = key(key_value);
        let repeat = KeyEvent {
            repeat: true,
            ..event.clone()
        };
        button.handle_event(Event::KeyboardInput(&repeat));
        assert_eq!(button.frame_request(), FrameRequest::default());

        let before = Instant::now();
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
            position: crate::graphics::Point::new(-1.0, -1.0),
        });
        assert_eq!(button.frame_request(), FrameRequest::default());
    }
}

#[test]
fn accessibility_menu_activation_keeps_focus_and_names_the_control() {
    use crate::{
        AccessibilityBuilder, FontContext,
        graphics::{Rect, text::FontMgr},
    };
    use accesskit::{
        Action as AccessibleAction, ActionRequest, HasPopup, Node, NodeId, Role, TreeId,
    };
    use std::{cell::Cell, rc::Rc};

    #[track_caller]
    fn published(button: &ActionButton<Action>, bounds: Rect) -> (NodeId, Node) {
        let mut builder = AccessibilityBuilder::new("fixture", bounds);
        let mut nodes = Vec::new();
        button.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
        builder
            .finish(nodes)
            .into_parts()
            .0
            .nodes
            .into_iter()
            .find(|(_, node)| node.role() == Role::Button)
            .unwrap()
    }

    let commands = PopupCommandQueue::new();
    let source = PopupSourceId::new();
    let enabled = ButtonEnabledHandle::new(true);
    let mut button = ActionButton::new(
        Button::with_style(Action, Appearance::Dark.button_style())
            .with_enabled_handle(enabled.clone()),
        |_| "fixture.menu.help",
        Appearance::Dark.tooltip_style(),
        &commands.producer(),
    )
    .with_menu(
        PopupMenuHandle::new([PopupMenuEntry::action(1, "fixture.first")]),
        source.clone(),
        200.0,
    );

    let bounds = Rect::from_wh(160.0, 40.0);
    button
        .layout(&FontContext::new(FontMgr::empty()), bounds)
        .unwrap();
    let (id, node) = published(&button, bounds);
    assert_eq!(node.label(), Some("fixture.menu"));
    assert_eq!(node.description(), Some("fixture.menu.help"));
    assert_eq!(node.has_popup(), Some(HasPopup::Menu));
    assert!(node.supports_action(AccessibleAction::ShowContextMenu));

    assert_eq!(node.is_expanded(), Some(false));
    assert!(node.supports_action(AccessibleAction::Expand));
    assert!(node.supports_action(AccessibleAction::Collapse));

    let request = |action| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: None,
    };

    for action in [
        AccessibleAction::Click,
        AccessibleAction::ShowContextMenu,
        AccessibleAction::Expand,
    ] {
        let update = button.handle_accessibility_action(&[], &request(action));

        assert!(update.needs_redraw && update.message.is_none());
        assert!(button.has_focus() && button.frame_request().deadline.is_some());
        let pending = button.frame_request();
        button.handle_accessibility_action(&[], &request(AccessibleAction::Expand));
        assert_eq!(button.frame_request(), pending);
        assert_eq!(published(&button, bounds).1.is_expanded(), Some(false));
        button.handle_accessibility_action(&[], &request(AccessibleAction::Collapse));
        assert_eq!(button.frame_request(), FrameRequest::default());
        assert!(commands.drain().is_empty());
    }

    let owner_changed = Rc::new(Cell::new(false));
    let opening = source.visible(&owner_changed).unwrap();
    assert!(owner_changed.replace(false));
    assert_eq!(published(&button, bounds).1.is_expanded(), Some(true));
    button.handle_accessibility_action(&[], &request(AccessibleAction::Expand));
    assert_eq!(button.frame_request(), FrameRequest::default());
    button.handle_accessibility_action(&[], &request(AccessibleAction::Collapse));
    assert!(matches!(&commands.drain()[..],
        [crate::popup::PopupCommand::Close { source_id }] if source.matches(source_id)));
    assert_eq!(published(&button, bounds).1.is_expanded(), Some(true));
    drop(opening);
    assert!(owner_changed.get());
    assert_eq!(published(&button, bounds).1.is_expanded(), Some(false));
    assert!(button.has_focus());

    enabled.set(false);
    let (_, disabled) = published(&button, bounds);
    assert!(disabled.is_disabled());
    for action in [
        AccessibleAction::Expand,
        AccessibleAction::Collapse,
        AccessibleAction::Click,
    ] {
        assert!(!disabled.supports_action(action));
        button.handle_accessibility_action(&[], &request(action));
    }
    assert_eq!(button.frame_request(), FrameRequest::default());
    assert!(commands.drain().is_empty());
}

#[cfg(win32_backend)]
#[test]
#[ignore = "uses a hidden native owner to dispatch pointer and keyboard events"]
fn action_menu_uses_the_click_or_the_center_of_the_focused_button() {
    use crate::{
        ClickSettings, ScrollFrame,
        appearance::theme::{AppearanceHandle, LiveAppearance},
        host::window::anchor::PopupAnchor,
        interaction::events::MouseButton,
        platform::{
            controls::scroll_regions as scroll,
            windowing::win32::desktop_test::with_hidden_native_window,
        },
        popup::PopupCommand,
    };

    #[track_caller]
    fn queued_anchor(
        queue: &PopupCommandQueue,
        fonts: &FontContext,
        appearance: &AppearanceHandle,
    ) -> PopupAnchor {
        let Ok([PopupCommand::Open { popup }]) = <[_; 1]>::try_from(queue.drain()) else {
            panic!("each activation must publish exactly one popup");
        };
        popup
            .into_popup(fonts, appearance, true)
            .spec(Default::default(), None)
            .anchor
    }

    with_hidden_native_window(|window| {
        let queue = PopupCommandQueue::new();
        let appearance = Appearance::Dark;
        let reader = LiveAppearance::new(appearance).reader();
        let fonts = FontContext::new(FontMgr::empty());
        let mut button = ActionButton::new(
            Button::with_style(Action, appearance.button_style()),
            |_| "",
            appearance.tooltip_style(),
            &queue.producer(),
        )
        .with_menu(
            PopupMenuHandle::new([PopupMenuEntry::action(1, "fixture.first")]),
            PopupSourceId::new(),
            200.0,
        );
        let bounds = Rect::from_xywh(10.0, 20.0, 160.0, 40.0);
        button.layout(&fonts, bounds).unwrap();

        // Distinct points catch both a cached pointer and a collapsed button
        // edge. Inspect the real queued request before any native popup opens.
        for (mouse_button, point) in [
            (MouseButton::Left, Point::new(18.0, 27.0)),
            (MouseButton::Right, Point::new(153.0, 49.0)),
        ] {
            for state in [ElementState::Pressed, ElementState::Released] {
                button.handle_event(Event::MouseInput {
                    state,
                    button: mouse_button,
                    position: Some(point),
                    window,
                    click_settings: ClickSettings::SINGLE,
                });
            }
            assert_eq!(
                queued_anchor(&queue, &fonts, &reader),
                PopupAnchor::Point(point)
            );
        }

        button.handle_event(Event::ContextMenu { window });
        assert_eq!(
            queued_anchor(&queue, &fonts, &reader),
            PopupAnchor::Point(bounds.center())
        );

        let scroll_host = scroll::Host::new(&scroll::Input::new(), window.native());
        for key_value in [Key::Named(NamedKey::Enter), Key::Character(" ".into())] {
            button.handle_event(Event::KeyboardInput(&key(key_value)));
            button.handle_event(Event::Frame {
                now: Instant::now(),
                window,
                scroll: ScrollFrame::new(&scroll_host),
            });
            assert_eq!(
                queued_anchor(&queue, &fonts, &reader),
                PopupAnchor::Point(bounds.center())
            );
        }
    })
    .unwrap();
}
