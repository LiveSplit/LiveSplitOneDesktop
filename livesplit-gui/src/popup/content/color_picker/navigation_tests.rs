//! Exercise the picker through its two host interfaces. Discover controls
//! through AccessKit so a host that skips a focus stop or drops an edit fails
//! even when the underlying color model works.

use crate::{
    AccessibilityBuilder, AccessibilityTreeState, ColorEditor, ColorEditorHandle, FontContext,
    PopupCommandQueue, PopupPanel, PopupUpdate, PopupValue, Window,
    accesskit::{Action, ActionData, ActionRequest, Node, Role, TreeId},
    appearance::theme::Appearance,
    graphics::{Rect, color::editing::ColorValue, text::FontMgr},
    interaction::events::{KeyEvent, ModifiersState, NamedKey},
    popup::{
        PopupAccessibilityInputs, PopupContent,
        content::{Input, color_picker::ColorPickerPopup},
    },
    text::editor::{EditCommand, test_context_menu_labels},
    widgets::{ColorPickerLabels, ColorPickerPopupRequest, Column, Event},
};
use std::rc::Rc;

#[track_caller]
fn hosts(labels: &Rc<ColorPickerLabels>, queue: &PopupCommandQueue) -> [Box<dyn PopupContent>; 2] {
    let color = ColorValue::from_rgb8(128, 80, 32);
    let appearance = Appearance::Dark;
    let style = appearance.color_picker_style();
    let width = style.popup_width;
    let producer = queue.producer();
    let picker = ColorPickerPopup::new(
        ColorPickerPopupRequest {
            color,
            style: style.clone(),
            logical_width: f64::from(width),
            clipboard: Default::default(),
            labels: labels.clone(),
        },
        producer.clone(),
    );
    let handle =
        ColorEditorHandle::new(color, style, labels.clone(), Default::default(), &producer);
    let mut previous = color;
    let editor = handle.clone();
    let panel = PopupPanel::<()>::with_styles(
        width,
        appearance.dropdown_style(),
        |styles| Column::new().push(ColorEditor::new(editor, appearance, styles)),
        move |_| {
            let color = handle.draft().color();
            if std::mem::replace(&mut previous, color) == color {
                PopupUpdate::none()
            } else {
                PopupUpdate::redraw_popup().with_result(PopupValue::Color(color))
            }
        },
    );
    let mut hosts: [Box<dyn PopupContent>; 2] = [Box::new(picker), Box::new(panel)];
    let fonts = FontContext::new(FontMgr::new());
    for host in &mut hosts {
        host.prepare(&fonts).unwrap();
    }
    hosts
}

fn tree(host: &dyn PopupContent) -> AccessibilityTreeState {
    let size = host.logical_size();
    let mut builder =
        AccessibilityBuilder::new("", Rect::from_wh(size.width as f32, size.height as f32));
    let children = host.accessibility(
        &mut builder,
        PopupAccessibilityInputs {
            text_input_menu_labels: &test_context_menu_labels(),
        },
    );
    builder.finish(children)
}

#[track_caller]
fn focused(host: &dyn PopupContent) -> Node {
    let (tree, _) = tree(host).into_parts();
    tree.nodes
        .into_iter()
        .find(|(id, _)| *id == tree.focus)
        .unwrap()
        .1
}

fn event(host: &mut dyn PopupContent, event: Event<'_>) -> PopupUpdate {
    host.input(Input::Widget(event))
}

fn key(host: &mut dyn PopupContent, key: NamedKey) -> PopupUpdate {
    event(host, Event::KeyboardInput(&KeyEvent::press_for_tests(key)))
}

#[test]
fn both_hosts_tab_through_the_same_controls_and_publish_arrow_edits() {
    let labels = Rc::new(ColorPickerLabels::for_tests());
    let queue = PopupCommandQueue::new();
    for mut host in hosts(&labels, &queue) {
        let host = host.as_mut();
        // Native text editors can deliver an interpreted Tab. Continue with
        // physical keys to exercise both routes within the same focus chain.
        event(
            host,
            Event::Edit {
                command: EditCommand::NextField { backwards: false },
                repeat: false,
                kill_buffer: &Default::default(),
                viewport: None,
            },
        );
        assert_eq!(focused(host).label(), Some(labels.saturation.as_str()));
        key(host, NamedKey::ArrowDown);
        assert_eq!(focused(host).label(), Some(labels.brightness.as_str()));
        for name in [
            &labels.eyedropper,
            &labels.copy_color,
            &labels.hue,
            &labels.opacity,
        ] {
            assert!(key(host, NamedKey::Tab).redraw_popup);
            assert_eq!(focused(host).label(), Some(name.as_str()));
        }
        event(host, Event::ModifiersChanged(ModifiersState::SHIFT));
        key(host, NamedKey::Tab);
        assert_eq!(focused(host).label(), Some(labels.hue.as_str()));
        event(host, Event::ModifiersChanged(ModifiersState::empty()));
        let before = focused(host).numeric_value().unwrap();
        assert!(matches!(
            key(host, NamedKey::ArrowRight).result,
            Some(PopupValue::Color(_))
        ));
        assert_eq!(focused(host).numeric_value(), Some(before + 1.0));
    }
}

#[test]
fn every_slider_accepts_focus_and_numeric_actions_in_both_hosts() {
    let labels = Rc::new(ColorPickerLabels::for_tests());
    let queue = PopupCommandQueue::new();
    for mut host in hosts(&labels, &queue) {
        for label in [
            &labels.hue,
            &labels.opacity,
            &labels.saturation,
            &labels.brightness,
        ] {
            let (tree, paths) = tree(host.as_ref()).into_parts();
            let (id, slider) = tree
                .nodes
                .iter()
                .find(|(_, node)| {
                    node.role() == Role::Slider && node.label() == Some(label.as_str())
                })
                .unwrap();
            assert_eq!(slider.description(), None);

            for (action, data, value) in [
                (Action::Focus, None, slider.numeric_value()),
                (
                    Action::SetValue,
                    Some(ActionData::NumericValue(40.0)),
                    Some(40.0),
                ),
                (Action::Increment, None, Some(41.0)),
                (Action::Decrement, None, Some(40.0)),
            ] {
                assert!(slider.supports_action(action));
                host.handle_accessibility_action(
                    &paths[id],
                    &ActionRequest {
                        target_tree: TreeId::ROOT,
                        target_node: *id,
                        action,
                        data,
                    },
                );
                let node = focused(host.as_ref());
                assert_eq!(node.label(), Some(label.as_str()));
                assert_eq!(node.numeric_value(), value);
            }
        }
    }
}

#[test]
fn a_first_native_shift_tab_enters_both_hosts_at_their_last_control() {
    let labels = Rc::new(ColorPickerLabels::for_tests());
    let queue = PopupCommandQueue::new();
    let window = Window::for_widget_test();
    let native = hosts(&labels, &queue);
    let interpreted = hosts(&labels, &queue);
    for (mut native, mut interpreted) in native.into_iter().zip(interpreted) {
        // The opener already had Shift held, so no modifier change reaches
        // the popup before the key: only the forwarded key carries it.
        native.input(Input::NativeKey {
            key: &KeyEvent::press_for_tests(NamedKey::Tab),
            window: &window,
            modifiers: ModifiersState::SHIFT,
        });
        event(
            interpreted.as_mut(),
            Event::Edit {
                command: EditCommand::NextField { backwards: true },
                repeat: false,
                kill_buffer: &Default::default(),
                viewport: None,
            },
        );

        let last = focused(interpreted.as_ref()).label().map(str::to_owned);
        assert_ne!(last.as_deref(), Some(labels.saturation.as_str()));
        assert_eq!(focused(native.as_ref()).label().map(str::to_owned), last);
    }
}
