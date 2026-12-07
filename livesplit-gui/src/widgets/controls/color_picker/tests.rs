//! Windowless picker construction, captured style and live model compatibility.
//!
//! Independent UI-thread models compare the explicit constructor with fluent
//! style replacement. Fixtures own CPU surfaces, publish no preferences and create no
//! native popups. Source identity allocation is inspected separately; native popup
//! lifecycles remain outside these fixtures.

use crate::{
    FrameRequest, PopupCommandQueue, PopupResult, PopupSourceId, PopupValue,
    appearance::theme::Appearance,
    graphics::{AlphaType, Color, ColorType, ImageInfo, surfaces, text::FontMgr},
    interaction::events::{Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey},
    text::editor::{EditCommand, KillBuffer},
    widgets::controls::color_picker::*,
};
use accesskit::TreeId;
use std::{cell::Cell, rc::Rc};

#[test]
fn live_popup_value_is_applied_by_the_owner_event_without_focus_or_paint() {
    let queue = PopupCommandQueue::new();
    let original = ColorValue::from_rgb8(20, 40, 80);
    let replacement = ColorValue::from_rgb8(80, 40, 20);
    let handle = ColorPickerHandle::new(original);

    let mut widget = ColorPicker::with_overlay_style(
        handle.clone(),
        "fixture.color",
        Rc::new(ColorPickerLabels::for_tests()),
        Appearance::Dark.color_picker_style(),
        &queue.producer(),
    );

    let unrelated = PopupResult::new(PopupSourceId::new(), PopupValue::Color(replacement));
    assert!(!Widget::<()>::handle_event(&mut widget, Event::PopupResult(&unrelated)).needs_redraw);
    assert_eq!(handle.get(), original);

    let result = PopupResult::new(widget.popup.source.clone(), PopupValue::Color(replacement));

    assert!(Widget::<()>::handle_event(&mut widget, Event::PopupResult(&result)).needs_redraw);
    assert_eq!(handle.get(), replacement);
    assert!(!Widget::<()>::handle_event(&mut widget, Event::PopupResult(&result)).needs_redraw);
}

// Bounded logical viewport and fractional button metrics expose snapping, border
// and checkerboard differences without depending on a display or font metrics.
const WIDTH: i32 = 128;
const HEIGHT: i32 = 80;
const ROW_BYTES: usize = WIDTH as usize * 4;
const INSET: f32 = 8.25;
const BUTTON_WIDTH: f32 = 73.5;
const BUTTON_HEIGHT: f32 = 37.25;
const REPLACEMENT: ColorValue = ColorValue::new(0.85, 0.2, 0.4, 0.25);

fn bounds() -> Rect {
    Rect::from_xywh(INSET, INSET, BUTTON_WIDTH, BUTTON_HEIGHT)
}

fn style(appearance: Appearance) -> ColorPickerStyle {
    let mut style = appearance.color_picker_style();
    // Logical-pixel button/checker/popup metrics distinguish supplied snapshots
    // from defaults while keeping the control's rendering behavior.
    style.button_width = BUTTON_WIDTH;
    style.button_height = BUTTON_HEIGHT;
    style.button_border_radius = 7.0;
    style.button_border_width = 2.5;
    style.checker_size = 3.5;
    style.popup_width = 311.0;
    style.gradient_width = 131.0;
    style
}

#[track_caller]
fn paint(widget: &mut ColorPicker, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded picker CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    Widget::<()>::draw(widget, surface.canvas(), fonts, false).expect("the picker draws on CPU");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

fn tree(widget: &ColorPicker) -> accesskit::TreeUpdate {
    let mut builder =
        AccessibilityBuilder::new("fixture", Rect::from_wh(WIDTH as f32, HEIGHT as f32));
    let mut nodes = Vec::new();
    Widget::<()>::append_accessibility(widget, &mut builder, &mut Vec::new(), &mut nodes);
    builder.finish(nodes).into_parts().0
}

#[track_caller]
fn assert_same(actual: &mut ColorPicker, reference: &mut ColorPicker, fonts: &FontContext) {
    assert!(
        paint(actual, fonts) == paint(reference, fonts),
        "picker paint matches the fluent replacement path"
    );

    assert_eq!(actual.handle.get(), reference.handle.get());
    assert_eq!(actual.accessible_label, reference.accessible_label);
    assert_eq!(actual.style.popup_width, reference.style.popup_width);
    assert_eq!(actual.style.gradient_width, reference.style.gradient_width);

    assert_eq!(
        actual.style.colors.popup_fill,
        reference.style.colors.popup_fill
    );

    assert_eq!(
        Widget::<()>::focused_rect(actual),
        Widget::<()>::focused_rect(reference)
    );

    assert_eq!(
        Widget::<()>::cursor_icon(actual),
        Widget::<()>::cursor_icon(reference)
    );

    assert_eq!(Widget::<()>::frame_request(actual), FrameRequest::default());

    assert_eq!(
        Widget::<()>::frame_request(reference),
        FrameRequest::default()
    );

    let actual_tree = tree(actual);
    let reference_tree = tree(reference);
    assert_eq!(actual_tree.focus, reference_tree.focus);
    assert_eq!(actual_tree.nodes.len(), reference_tree.nodes.len());

    for ((_, actual), (_, expected)) in actual_tree.nodes.iter().zip(&reference_tree.nodes) {
        assert_eq!(actual.role(), expected.role());
        assert_eq!(actual.label(), expected.label());
        assert_eq!(actual.bounds(), expected.bounds());
        assert_eq!(actual.value(), expected.value());
        assert_eq!(actual.has_popup(), expected.has_popup());
    }
}

#[test]
fn explicit_style_matches_original_paint_metrics_accessibility_and_live_color() {
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [Appearance::Dark, Appearance::Light] {
        for color in [
            ColorValue::from_rgb8(20, 40, 80),
            ColorValue::new(0.2, 0.4, 0.8, 0.5),
            ColorValue::new(0.2, 0.4, 0.8, 0.0),
            ColorValue::new(-0.5, 1.5, 0.2, 1.2),
        ] {
            let mut actual = ColorPicker::with_overlay_style(
                ColorPickerHandle::new(color),
                "module.色",
                Rc::new(ColorPickerLabels::for_tests()),
                style(appearance),
                &PopupCommandQueue::new().producer(),
            );

            let mut reference = ColorPicker::with_overlay_style(
                ColorPickerHandle::new(color),
                "module.色",
                Rc::new(ColorPickerLabels::for_tests()),
                Appearance::Dark.color_picker_style(),
                &PopupCommandQueue::new().producer(),
            )
            .with_style(style(appearance));
            let measure = Widget::<()>::measure(&mut actual, &fonts, WIDTH as f32)
                .expect("the explicit picker measures");
            let expected = Widget::<()>::measure(&mut reference, &fonts, WIDTH as f32)
                .expect("the replacement picker measures");

            assert_eq!(
                (measure.width, measure.height),
                (expected.width, expected.height)
            );

            assert_eq!(
                (measure.width, measure.height),
                (BUTTON_WIDTH, BUTTON_HEIGHT)
            );

            for widget in [&mut actual, &mut reference] {
                Widget::<()>::layout(widget, &fonts, bounds()).expect("the picker lays out");
            }

            assert_same(&mut actual, &mut reference, &fonts);

            for widget in [&mut actual, &mut reference] {
                let update = Widget::<()>::handle_event(
                    widget,
                    Event::PointerPosition {
                        position: bounds().center(),
                    },
                );

                assert!(update.needs_redraw && update.message.is_none());
                widget.click.input(ElementState::Pressed, Some(()));
            }

            assert_same(&mut actual, &mut reference, &fonts);

            for widget in [&mut actual, &mut reference] {
                let target_node = tree(widget)
                    .nodes
                    .into_iter()
                    .find(|(_, node)| node.role() == Role::ColorWell)
                    .map(|(id, _)| id)
                    .expect("the laid-out picker exposes its accessible button");

                let update = Widget::<()>::handle_accessibility_action(
                    widget,
                    &[],
                    &ActionRequest {
                        action: Action::Focus,
                        target_tree: TreeId::ROOT,
                        target_node,
                        data: None,
                    },
                );

                assert!(update.needs_redraw && update.message.is_none());
                assert!(widget.focused && widget.focus_visible && !widget.click.is_pressed());
                assert!(widget.handle.set(REPLACEMENT));
            }

            assert_same(&mut actual, &mut reference, &fonts);

            for widget in [&mut actual, &mut reference] {
                let target_node = tree(widget).focus;

                let update = Widget::<()>::handle_accessibility_action(
                    widget,
                    &[],
                    &ActionRequest {
                        action: Action::Blur,
                        target_tree: TreeId::ROOT,
                        target_node,
                        data: None,
                    },
                );

                assert!(update.needs_redraw && update.message.is_none());
                Widget::<()>::handle_event(widget, Event::CursorLeft);
            }

            assert_same(&mut actual, &mut reference, &fonts);
        }
    }
}

// These observations are fixture-owned on one UI thread. Label conversion may
// reenter the shared model; neither constructor nor fluent builder may borrow it
// across that caller code or retain the converter for later execution.
struct UpdatingLabel {
    handle: ColorPickerHandle,
    conversions: Rc<Cell<usize>>,
    text: &'static str,
}

impl From<UpdatingLabel> for String {
    fn from(label: UpdatingLabel) -> Self {
        label.conversions.set(label.conversions.get() + 1);
        label.handle.set(REPLACEMENT);
        label.text.to_owned()
    }
}

#[test]
fn constructor_converts_the_label_once_and_keeps_color_model_updates_live() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let handle = ColorPickerHandle::new(ColorValue::from_rgb8(20, 40, 80));
        let conversions = Rc::new(Cell::new(0));

        let label = UpdatingLabel {
            handle: handle.clone(),
            conversions: conversions.clone(),
            text: "module.converted",
        };

        let widget = ColorPicker::with_overlay_style(
            handle.clone(),
            label,
            Rc::new(ColorPickerLabels::for_tests()),
            style(appearance),
            &PopupCommandQueue::new().producer(),
        );

        assert_eq!(conversions.get(), 1);
        assert!(Rc::ptr_eq(&handle.0, &widget.handle.0));
        assert_eq!(widget.handle.get(), REPLACEMENT);
        assert_eq!(widget.accessible_label, "module.converted");
        assert!(widget.layout.is_none());
        assert!(
            !widget.focused
                && !widget.focus_visible
                && !widget.hovered
                && !widget.click.is_pressed()
        );

        assert_eq!(
            Widget::<()>::frame_request(&widget),
            FrameRequest::default()
        );
    }
}

#[test]
fn constructors_and_fluent_builders_preserve_model_identity_and_mounted_state() {
    let fonts = FontContext::new(FontMgr::new());

    for explicit in [false, true] {
        let handle = ColorPickerHandle::new(ColorValue::from_rgb8(20, 40, 80));
        let retained = handle.clone();

        let mut widget = {
            // A caller-owned borrow proves construction itself does not sample
            // color. This plain authored label deliberately does not reenter it.
            let _state = handle.0.borrow_mut();

            if explicit {
                ColorPicker::with_overlay_style(
                    retained,
                    "module.label",
                    Rc::new(ColorPickerLabels::for_tests()),
                    style(Appearance::Dark),
                    &PopupCommandQueue::new().producer(),
                )
            } else {
                ColorPicker::with_overlay_style(
                    retained,
                    "module.label",
                    Rc::new(ColorPickerLabels::for_tests()),
                    Appearance::Dark.color_picker_style(),
                    &PopupCommandQueue::new().producer(),
                )
                .with_style(style(Appearance::Dark))
            }
        };

        Widget::<()>::layout(&mut widget, &fonts, bounds()).expect("the retained picker lays out");
        Widget::<()>::focus_first(&mut widget);

        Widget::<()>::handle_event(
            &mut widget,
            Event::PointerPosition {
                position: bounds().center(),
            },
        );

        widget.click.input(ElementState::Pressed, Some(()));
        let cursor = widget.cursor_position;
        let conversions = Rc::new(Cell::new(0));
        widget = widget
            .with_style(style(Appearance::Light))
            .with_accessible_label(UpdatingLabel {
                handle: handle.clone(),
                conversions: conversions.clone(),
                text: "module.replacement",
            });
        assert_eq!(conversions.get(), 1);
        assert!(Rc::ptr_eq(&handle.0, &widget.handle.0));
        assert_eq!(widget.handle.get(), REPLACEMENT);
        assert_eq!(widget.accessible_label, "module.replacement");

        assert_eq!(
            widget
                .layout
                .as_ref()
                .expect("the builders retain mounted layout")
                .rect,
            bounds()
        );

        assert_eq!(widget.cursor_position, cursor);
        assert!(
            widget.focused && widget.focus_visible && widget.hovered && widget.click.is_pressed()
        );

        assert_eq!(
            widget.style.colors.popup_fill,
            Appearance::Light.color_picker_style().colors.popup_fill
        );

        assert_eq!(Widget::<()>::focused_rect(&widget), Some(bounds()));

        assert_eq!(
            Widget::<()>::frame_request(&widget),
            FrameRequest::default()
        );
    }
}

#[test]
fn keyboard_and_accessibility_activation_schedule_one_owner_frame_and_blur_cancels_it() {
    let queue = PopupCommandQueue::new();
    let mut picker = ColorPicker::with_overlay_style(
        ColorPickerHandle::new(REPLACEMENT),
        "fixture.stop",
        Rc::new(ColorPickerLabels::for_tests()),
        style(Appearance::Dark),
        &queue.producer(),
    );
    Widget::<()>::layout(&mut picker, &FontContext::new(FontMgr::new()), bounds()).unwrap();
    let key = KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        logical_key: Key::Named(NamedKey::Enter),
        key_without_modifiers: Key::Named(NamedKey::Enter),
        state: ElementState::Pressed,
        location: KeyLocation::Standard,
        repeat: false,
        text: None,
        text_with_all_modifiers: None,
    };
    assert!(!Widget::<()>::handle_event(&mut picker, Event::KeyboardInput(&key)).needs_redraw);
    Widget::<()>::focus_first(&mut picker);
    assert!(Widget::<()>::handle_event(&mut picker, Event::KeyboardInput(&key)).needs_redraw);
    let frame = Widget::<()>::frame_request(&picker);
    assert!(frame.deadline.is_some());
    let request = ActionRequest {
        action: Action::Click,
        target_node: tree(&picker).focus,
        target_tree: TreeId::ROOT,
        data: None,
    };
    Widget::<()>::handle_accessibility_action(&mut picker, &[], &request);
    assert_eq!(Widget::<()>::frame_request(&picker), frame);
    Widget::<()>::clear_focus(&mut picker);
    assert_eq!(
        Widget::<()>::frame_request(&picker),
        FrameRequest::default()
    );
    Widget::<()>::handle_accessibility_action(&mut picker, &[], &request);
    assert!(Widget::<()>::frame_request(&picker).deadline.is_some());
    Widget::<()>::handle_event(&mut picker, Event::WindowFocused(false));
    assert_eq!(
        Widget::<()>::frame_request(&picker),
        FrameRequest::default()
    );
    let act = |picker: &mut ColorPicker, action| {
        Widget::<()>::handle_accessibility_action(
            picker,
            &[],
            &ActionRequest {
                action,
                ..request.clone()
            },
        )
    };
    let button = |picker: &ColorPicker| {
        tree(picker)
            .nodes
            .into_iter()
            .find(|(_, node)| node.role() == Role::ColorWell)
            .unwrap()
            .1
    };
    assert_eq!(button(&picker).value(), Some("#D9336640"));
    assert!(button(&picker).supports_action(Action::Expand));
    assert!(button(&picker).supports_action(Action::Collapse));
    assert!(act(&mut picker, Action::Expand).needs_redraw);
    assert_eq!(button(&picker).is_expanded(), Some(false));
    assert!(act(&mut picker, Action::Collapse).needs_redraw);
    assert_eq!(
        Widget::<()>::frame_request(&picker),
        FrameRequest::default()
    );
    assert!(queue.drain().is_empty());

    picker.popup.open(bounds(), |_, _| true);
    let opening = picker.popup.source.visible(&Rc::default()).unwrap();
    assert_eq!(button(&picker).is_expanded(), Some(true));
    assert!(!act(&mut picker, Action::Expand).needs_redraw);
    assert!(act(&mut picker, Action::Collapse).needs_redraw);
    assert!(matches!(
        queue.drain().as_slice(),
        [crate::popup::PopupCommand::Close { source_id }]
            if source_id.matches(&picker.popup.source)
    ));
    drop(opening);
    assert_eq!(button(&picker).is_expanded(), Some(false));
}

#[track_caller]
fn editable_picker() -> (ColorPicker, PopupCommandQueue) {
    let queue = PopupCommandQueue::new();
    let mut picker = ColorPicker::with_overlay_style(
        ColorPickerHandle::new(REPLACEMENT),
        "fixture.color",
        Rc::new(ColorPickerLabels::for_tests()),
        style(Appearance::Dark),
        &queue.producer(),
    );
    Widget::<()>::layout(&mut picker, &FontContext::new(FontMgr::new()), bounds()).unwrap();
    (picker, queue)
}

#[test]
fn color_button_publishes_focus_scoped_menu_actions_and_accepts_an_accessible_value() {
    let (mut picker, queue) = editable_picker();
    assert!(Widget::<()>::editing(&picker).is_none());
    Widget::<()>::focus_first(&mut picker);
    let context = Widget::<()>::editing(&picker).unwrap();
    assert!(context.availability.can_copy && context.availability.can_paste);
    assert!(!context.availability.can_cut && !context.availability.can_select_all);
    let tree = tree(&picker);
    let button = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
    for action in [Action::SetValue, Action::ShowContextMenu] {
        assert!(button.1.supports_action(action));
    }
    let mut request = ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: tree.focus,
        data: None,
    };
    for (input, changed) in [("#abc8", true), ("#AABBCC88", false), ("nonsense", false)] {
        request.data = Some(accesskit::ActionData::Value(input.into()));
        assert_eq!(
            Widget::<()>::handle_accessibility_action(&mut picker, &[], &request).needs_redraw,
            changed
        );
        assert_eq!(picker.handle.get().to_string(), "#AABBCC88");
    }
    assert!(queue.drain().is_empty());
    assert!(Widget::<()>::frame_request(&picker).deadline.is_none());
    request.action = Action::ShowContextMenu;
    request.data = None;
    Widget::<()>::handle_accessibility_action(&mut picker, &[], &request);
    assert!(Widget::<()>::frame_request(&picker).deadline.is_some());
    Widget::<()>::clear_focus(&mut picker);
    Widget::<()>::focus_first(&mut picker);
    assert!(!context.target.is_live());
    assert!(Widget::<()>::frame_request(&picker).deadline.is_none());
}

#[test]
#[ignore = "writes the system clipboard; run only in a disposable desktop session"]
fn focused_color_button_clipboard_round_trip() {
    let (mut picker, queue) = editable_picker();
    let mut clipboard = arboard::Clipboard::new().unwrap();
    clipboard.set_text("fixture.before").unwrap();
    let buffer = KillBuffer::default();
    let edit = |command| Event::Edit {
        command,
        repeat: false,
        kill_buffer: &buffer,
        viewport: None,
    };
    Widget::<()>::handle_event(&mut picker, edit(EditCommand::Copy));
    assert_eq!(clipboard.get_text().unwrap(), "fixture.before");
    Widget::<()>::focus_first(&mut picker);
    Widget::<()>::handle_event(&mut picker, edit(EditCommand::Copy));
    assert_eq!(clipboard.get_text().unwrap(), REPLACEMENT.to_string());
    clipboard.set_text("#fc08").unwrap();
    let paste = KeyEvent::press_for_tests(NamedKey::Paste);
    assert!(Widget::<()>::handle_event(&mut picker, Event::KeyboardInput(&paste)).needs_redraw);
    assert_eq!(picker.handle.get().to_string(), "#FFCC0088");
    clipboard.set_text("invalid").unwrap();
    assert!(!Widget::<()>::handle_event(&mut picker, edit(EditCommand::Paste)).needs_redraw);
    assert_eq!(picker.handle.get().to_string(), "#FFCC0088");
    assert!(queue.drain().is_empty());
}
