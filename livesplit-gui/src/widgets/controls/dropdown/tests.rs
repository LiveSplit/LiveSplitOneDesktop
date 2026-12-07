//! Windowless dropdown constructor compatibility and captured-style behavior.
//!
//! These fixtures own independent models, CPU fonts and surfaces. They compare
//! the explicit constructor with the fluent replacement path without publishing
//! preferences, opening popups or changing native focus and source identity.
//! Accessibility-close cases publish only to their explicitly owned fixture queues.

use crate::{
    PopupResult, PopupSourceId, PopupValue,
    appearance::theme::Appearance,
    graphics::{AlphaType, Color, ColorType, ImageInfo, surfaces, text::FontMgr},
    interaction::events::{Key, KeyEvent, NamedKey},
    popup as popup_runtime,
    widgets::controls::dropdown::*,
};
use accesskit::{ActionData, TreeId};

#[test]
fn narrow_picker_fields_keep_the_value_and_chevron_inside_their_bounds() {
    let style = Appearance::Light.dropdown_style();
    for width in [0.0, 4.0, 15.0, 40.0, 180.0] {
        let rect = Rect::from_xywh(7.0, 9.0, width, style.min_height);
        let layout = DropdownLayout::new(rect, &style);
        assert!(rect.left <= layout.value_rect.left && layout.value_rect.width() >= 0.0);
        assert!(layout.value_rect.right <= layout.indicator_rect.left);
        assert!(layout.indicator_rect.right <= rect.right);
        if width >= 40.0 {
            assert_eq!(layout.value_rect.left, rect.left + style.padding_x);
            assert_eq!(layout.indicator_rect.right, rect.right - style.padding_x);
            assert_eq!(
                layout.indicator_rect.left - layout.value_rect.right,
                style.indicator_gap
            );
        }
    }
}

#[test]
fn fixed_choices_preserve_caption_geometry_and_open_without_accepting_text() {
    let fonts = FontContext::new(FontMgr::new());
    let queue = popup_runtime::PopupCommandQueue::new();
    let model = DropdownHandle::new(["", "module.first", "module.second"], Some(1));
    let mut named = Dropdown::with_overlay_style(
        model.clone(),
        "",
        Appearance::Dark.dropdown_style(),
        &queue.producer(),
    )
    .with_accessibility_label("module.field");

    let mut plain = Dropdown::with_overlay_style(
        model.clone(),
        "",
        Appearance::Dark.dropdown_style(),
        &queue.producer(),
    );

    let named_measure = Widget::<()>::measure(&mut named, &fonts, 300.0).unwrap();
    let plain_measure = Widget::<()>::measure(&mut plain, &fonts, 300.0).unwrap();

    assert_eq!(
        (named_measure.width, named_measure.height),
        (plain_measure.width, plain_measure.height)
    );

    Widget::<()>::layout(
        &mut named,
        &fonts,
        Rect::from_wh(300.0, named_measure.height),
    )
    .unwrap();
    let mut builder =
        AccessibilityBuilder::new("fixture", Rect::from_wh(300.0, named_measure.height));
    let mut nodes = Vec::new();
    Widget::<()>::append_accessibility(&named, &mut builder, &mut Vec::new(), &mut nodes);
    let (initial, _) = builder.finish(nodes).into_parts();
    let (node_id, node) = initial
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::ComboBox)
        .unwrap();
    assert_eq!(node.label(), Some("module.field"));
    assert_eq!(node.value(), Some("module.first"));

    assert!(node.is_read_only());
    assert!(!node.supports_action(Action::SetValue));
    assert!(node.supports_action(Action::Expand));
    assert!(node.supports_action(Action::Collapse));
    assert_eq!(node.is_expanded(), Some(false));
    let request = |action, data| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: *node_id,
        data,
    };
    for value in ["module.unlisted", "module.second", ""] {
        let update = Widget::<()>::handle_accessibility_action(
            &mut named,
            &[],
            &request(Action::SetValue, Some(ActionData::Value(value.into()))),
        );
        assert!(!update.needs_redraw);
        assert_eq!(model.selected_index(), Some(1));
    }

    let act = |widget: &mut Dropdown, action| {
        Widget::<()>::handle_accessibility_action(widget, &[], &request(action, None)).needs_redraw
    };
    assert!(act(&mut named, Action::Expand));
    assert!(!act(&mut named, Action::Expand));
    assert!(named.pending_open.is_some());
    assert!(act(&mut named, Action::Collapse));
    assert!(named.pending_open.is_none());
    let visible = named.popup.source.visible(&Rc::default()).unwrap();
    let expanded = |widget: &Dropdown| {
        tree(widget)
            .nodes
            .into_iter()
            .find(|(_, node)| node.role() == Role::ComboBox)
            .unwrap()
            .1
            .is_expanded()
    };
    assert_eq!(expanded(&named), Some(true));
    assert!(!act(&mut named, Action::Expand));
    drop(visible);
    assert_eq!(expanded(&named), Some(false));
}

#[test]
fn native_activation_does_not_grant_focus_to_an_untouched_dropdown() {
    let queue = popup_runtime::PopupCommandQueue::new();

    let mut widget = Dropdown::with_overlay_style(
        DropdownHandle::new(["fixture"], None),
        "",
        Appearance::Dark.dropdown_style(),
        &queue.producer(),
    );

    for active in [false, true, false, true] {
        Widget::<()>::handle_event(&mut widget, Event::WindowFocused(active));
        assert!(!Widget::<()>::has_focus(&widget));
    }
}

#[test]
fn keyboard_opening_preserves_the_value_and_native_popup_blur_keeps_logical_focus() {
    let queue = popup_runtime::PopupCommandQueue::new();
    let model = DropdownHandle::new(["fixture.first", "fixture.second"], Some(1));

    let mut dropdown = Dropdown::with_overlay_style(
        model.clone(),
        "",
        Appearance::Dark.dropdown_style(),
        &queue.producer(),
    );

    Widget::<()>::focus_first(&mut dropdown);

    let mut space = KeyEvent::press_for_tests(NamedKey::Enter);
    space.logical_key = Key::Character(" ".into());
    space.key_without_modifiers = space.logical_key.clone();

    for event in [KeyEvent::press_for_tests(NamedKey::Enter), space] {
        assert!(
            Widget::<()>::handle_event(&mut dropdown, Event::KeyboardInput(&event)).needs_redraw
        );
        assert!(Widget::<()>::frame_request(&dropdown).deadline.is_some());
        assert_eq!(model.selected_index(), Some(1));

        Widget::<()>::handle_event(&mut dropdown, Event::WindowFocused(false));
        assert!(Widget::<()>::has_focus(&dropdown));
        assert!(Widget::<()>::frame_request(&dropdown).deadline.is_none());
        Widget::<()>::handle_event(&mut dropdown, Event::WindowFocused(true));
        assert!(Widget::<()>::has_focus(&dropdown));
    }

    Widget::<()>::clear_focus(&mut dropdown);
    assert!(!Widget::<()>::has_focus(&dropdown));
}

#[test]
fn popup_result_updates_only_its_opener_without_follow_up_input() {
    let queue = popup_runtime::PopupCommandQueue::new();
    let model = DropdownHandle::new(["first", "second"], Some(0));

    let mut widget = Dropdown::with_overlay_style(
        model.clone(),
        "",
        Appearance::Dark.dropdown_style(),
        &queue.producer(),
    );

    for (source, expected, redraw) in [
        (PopupSourceId::new(), Some(0), false),
        (widget.popup.source.clone(), Some(1), true),
    ] {
        let result = PopupResult::new(source, PopupValue::Dropdown(1));
        let update = Widget::<()>::handle_event(&mut widget, Event::PopupResult(&result));
        assert_eq!(model.selected_index(), expected);
        assert_eq!(update.needs_redraw, redraw);
    }

    let stale = PopupResult::new(
        widget.popup.source.clone(),
        PopupValue::Dropdown(usize::MAX),
    );

    Widget::<()>::handle_event(&mut widget, Event::PopupResult(&stale));
    assert_eq!(model.selected_index(), None);
}

// Bounded logical viewport for authored Unicode values and custom control metrics.
const WIDTH: i32 = 480;
const HEIGHT: i32 = 100;
const ROW_BYTES: usize = WIDTH as usize * 4;
const INSET: f32 = 8.0;
const ITEMS: [&str; 3] = ["module.first", "module.選択", "module.last"];

#[test]
fn row_navigation_wraps_from_selection_or_directional_edge_and_ignores_releases() {
    let queue = popup_runtime::PopupCommandQueue::new();

    let mut widget = Dropdown::with_overlay_style(
        DropdownHandle::new(ITEMS, None),
        "",
        Appearance::Dark.dropdown_style(),
        &queue.producer(),
    );

    Widget::<()>::focus_first(&mut widget);

    for (initial, named, expected) in [
        (None, NamedKey::ArrowUp, 2),
        (None, NamedKey::ArrowDown, 0),
        (Some(0), NamedKey::ArrowUp, 2),
        (Some(2), NamedKey::ArrowDown, 0),
        (Some(1), NamedKey::Home, 0),
        (Some(0), NamedKey::End, 2),
    ] {
        widget.handle.set_selected(initial);
        let event = KeyEvent::press_for_tests(named);
        let update = Widget::<()>::handle_event(&mut widget, Event::KeyboardInput(&event));
        assert_eq!(widget.handle.selected_index(), Some(expected));
        assert_eq!(update.needs_redraw, initial != Some(expected));
        assert!(update.message.is_none());
        let mut released = event;
        released.state = ElementState::Released;
        assert!(
            !Widget::<()>::handle_event(&mut widget, Event::KeyboardInput(&released)).needs_redraw
        );
        assert_eq!(widget.handle.selected_index(), Some(expected));
    }

    for items in [&ITEMS[..1], &[][..]] {
        widget.handle.set_items(items.iter().copied());
        widget.handle.set_selected((!items.is_empty()).then_some(0));

        for named in [
            NamedKey::ArrowUp,
            NamedKey::ArrowDown,
            NamedKey::Home,
            NamedKey::End,
        ] {
            let event = KeyEvent::press_for_tests(named);
            assert!(
                !Widget::<()>::handle_event(&mut widget, Event::KeyboardInput(&event)).needs_redraw
            );
        }
    }

    assert!(queue.drain().is_empty());
}

#[test]
fn accessibility_blur_routes_close_to_the_supplied_queue_and_survives_consumer_drop() {
    use crate::popup::{PopupCommand, PopupCommandQueue};

    let commands = PopupCommandQueue::new();
    let independent = PopupCommandQueue::new();

    let mut widget = Dropdown::with_overlay_style(
        DropdownHandle::new(ITEMS, Some(1)),
        "fixture.placeholder",
        Appearance::Dark.dropdown_style(),
        &commands.producer(),
    );

    // This identity is consumed only by the widget; no native accessibility
    // adapter or window is constructed for a source-specific close request.
    let blur = ActionRequest {
        action: Action::Blur,
        target_tree: TreeId::ROOT,
        target_node: accesskit::NodeId(1),
        data: None,
    };

    widget.focused = true;
    widget.focus_visible = true;
    widget.click.input(ElementState::Pressed, Some(()));
    let update = Widget::<()>::handle_accessibility_action(&mut widget, &[], &blur);
    assert!(update.needs_redraw);
    assert!(!widget.focused && !widget.focus_visible && !widget.click.is_pressed());
    assert!(matches!(
        &commands.drain()[..],
        [PopupCommand::Close { .. }]
    ));
    assert!(independent.drain().is_empty());
    drop(commands);
    widget.focused = true;
    let update = Widget::<()>::handle_accessibility_action(&mut widget, &[], &blur);
    assert!(update.needs_redraw);
    assert!(!widget.focused && !widget.focus_visible && !widget.click.is_pressed());
    assert!(independent.drain().is_empty());
}

fn custom_style(appearance: Appearance) -> DropdownStyle {
    let mut style = appearance.dropdown_style();
    // Logical-pixel metrics distinguish supplied styles from themed defaults.
    style.padding_x = 13.0;
    style.padding_y = 7.0;
    style.min_width = 180.0;
    style.min_height = 42.0;
    style.indicator_size = 11.0;
    style.indicator_gap = 9.0;
    style.border_width = 1.5;
    style.focused_border_width = 2.5;
    style
}

#[track_caller]
fn paint(widget: &mut Dropdown, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded dropdown CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    Widget::<()>::draw(widget, surface.canvas(), fonts, false).expect("the dropdown draws on CPU");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

fn tree(widget: &Dropdown) -> accesskit::TreeUpdate {
    let mut builder =
        AccessibilityBuilder::new("fixture", Rect::from_wh(WIDTH as f32, HEIGHT as f32));
    let mut nodes = Vec::new();
    Widget::<()>::append_accessibility(widget, &mut builder, &mut Vec::new(), &mut nodes);
    builder.finish(nodes).into_parts().0
}

#[track_caller]
fn assert_same(actual: &mut Dropdown, reference: &mut Dropdown, fonts: &FontContext) {
    assert!(
        paint(actual, fonts) == paint(reference, fonts),
        "dropdown paint matches the fluent replacement path"
    );

    assert_eq!(
        actual.handle.selected_index(),
        reference.handle.selected_index()
    );

    assert_eq!(actual.placeholder, reference.placeholder);

    assert_eq!(
        Widget::<()>::focused_rect(actual),
        Widget::<()>::focused_rect(reference)
    );

    assert_eq!(
        Widget::<()>::cursor_icon(actual),
        Widget::<()>::cursor_icon(reference)
    );

    assert!(!Widget::<()>::frame_request(actual).animation);
    let actual_tree = tree(actual);
    let reference_tree = tree(reference);
    assert_eq!(actual_tree.focus, reference_tree.focus);
    assert_eq!(actual_tree.nodes.len(), reference_tree.nodes.len());

    for ((_, actual), (_, expected)) in actual_tree.nodes.iter().zip(&reference_tree.nodes) {
        assert_eq!(actual.role(), expected.role());
        assert_eq!(actual.bounds(), expected.bounds());
        assert_eq!(actual.value(), expected.value());
        assert_eq!(actual.placeholder(), expected.placeholder());
        assert_eq!(actual.has_popup(), expected.has_popup());
        assert_eq!(actual.is_expanded(), expected.is_expanded());
    }
}

#[test]
fn explicit_style_matches_original_paint_layout_selection_and_accessibility() {
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [Appearance::Dark, Appearance::Light] {
        for (items, selected) in [(&ITEMS[..], None), (&ITEMS[..], Some(1)), (&[][..], None)] {
            let mut actual = Dropdown::with_overlay_style(
                DropdownHandle::new(items.iter().copied(), selected),
                "module.placeholder",
                custom_style(appearance),
                &popup_runtime::PopupCommandQueue::new().producer(),
            );

            let mut reference = Dropdown::with_overlay_style(
                DropdownHandle::new(items.iter().copied(), selected),
                "module.placeholder",
                Appearance::Dark.dropdown_style(),
                &popup_runtime::PopupCommandQueue::new().producer(),
            )
            .with_style(custom_style(appearance));
            let measure = Widget::<()>::measure(&mut actual, &fonts, WIDTH as f32 - INSET * 2.0)
                .expect("the explicit dropdown measures");
            let expected =
                Widget::<()>::measure(&mut reference, &fonts, WIDTH as f32 - INSET * 2.0)
                    .expect("the replacement dropdown measures");

            assert_eq!(
                (measure.width, measure.height),
                (expected.width, expected.height)
            );

            let bounds = Rect::from_xywh(INSET, INSET, measure.width, measure.height);

            for widget in [&mut actual, &mut reference] {
                Widget::<()>::layout(widget, &fonts, bounds).expect("the dropdown lays out");
            }

            assert_same(&mut actual, &mut reference, &fonts);

            for widget in [&mut actual, &mut reference] {
                let update = Widget::<()>::handle_event(
                    widget,
                    Event::PointerPosition {
                        position: Point::new(INSET + 1.0, INSET + 1.0),
                    },
                );

                assert!(update.needs_redraw && update.message.is_none());
                assert!(Widget::<()>::focus_first(widget));
            }

            assert_same(&mut actual, &mut reference, &fonts);

            for named in [
                NamedKey::ArrowDown,
                NamedKey::ArrowUp,
                NamedKey::End,
                NamedKey::Home,
            ] {
                let key = KeyEvent::press_for_tests(named);
                let actual_update =
                    Widget::<()>::handle_event(&mut actual, Event::KeyboardInput(&key));
                let expected_update =
                    Widget::<()>::handle_event(&mut reference, Event::KeyboardInput(&key));
                assert_eq!(actual_update.needs_redraw, expected_update.needs_redraw);
                assert!(actual_update.message.is_none() && expected_update.message.is_none());
                assert_same(&mut actual, &mut reference, &fonts);
            }

            for widget in [&mut actual, &mut reference] {
                let result = PopupResult::new(widget.popup.source.clone(), PopupValue::Dropdown(1));
                let update = Widget::<()>::handle_event(widget, Event::PopupResult(&result));

                assert!(update.message.is_none());

                assert_eq!(
                    widget.handle.selected_index(),
                    (!items.is_empty()).then_some(1)
                );
            }

            assert_same(&mut actual, &mut reference, &fonts);

            for widget in [&mut actual, &mut reference] {
                widget.handle.set_items(["module.changed"]);
                widget.handle.set_selected(Some(0));
            }

            assert_same(&mut actual, &mut reference, &fonts);
        }
    }
}

struct ChangingPlaceholder(DropdownHandle);

impl From<ChangingPlaceholder> for String {
    fn from(placeholder: ChangingPlaceholder) -> Self {
        // Caller conversion may reenter the model. Constructors must neither
        // borrow it across conversion nor cache a stale selection before it.
        placeholder.0.set_selected(Some(1));
        "module.placeholder".to_owned()
    }
}

#[test]
fn constructor_allows_placeholder_conversion_to_update_the_shared_model() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let handle = DropdownHandle::new(ITEMS, Some(0));
        let placeholder = ChangingPlaceholder(handle.clone());

        let widget = Dropdown::with_overlay_style(
            handle,
            placeholder,
            custom_style(appearance),
            &popup_runtime::PopupCommandQueue::new().producer(),
        );

        assert_eq!(widget.handle.selected_index(), Some(1));
        assert_eq!(widget.placeholder, "module.placeholder");
        assert!(widget.layout.is_none());
        assert!(
            !widget.focused
                && !widget.focus_visible
                && !widget.hovered
                && !widget.click.is_pressed()
        );
    }
}

#[test]
fn fluent_replacement_preserves_existing_layout_focus_gesture_and_model() {
    let fonts = FontContext::new(FontMgr::new());
    let handle = DropdownHandle::new(ITEMS, Some(1));

    let mut widget = Dropdown::with_overlay_style(
        handle.clone(),
        "module.placeholder",
        custom_style(Appearance::Dark),
        &popup_runtime::PopupCommandQueue::new().producer(),
    );

    // A fixed logical rectangle makes retention independent of host font metrics.
    let bounds = Rect::from_xywh(INSET, INSET, 300.0, 42.0);
    Widget::<()>::layout(&mut widget, &fonts, bounds).expect("the dropdown lays out");
    Widget::<()>::focus_first(&mut widget);

    Widget::<()>::handle_event(
        &mut widget,
        Event::PointerPosition {
            position: Point::new(INSET + 1.0, INSET + 1.0),
        },
    );

    widget.click.input(ElementState::Pressed, Some(()));
    let layout = widget.layout.expect("the mounted dropdown retains layout");
    let cursor = widget.cursor_position;
    widget = widget
        .with_style(custom_style(Appearance::Light))
        .placeholder("module.replacement");
    let retained = widget.layout.expect("the fluent builders preserve layout");
    assert_eq!(retained.rect, layout.rect);
    assert_eq!(retained.value_rect, layout.value_rect);
    assert_eq!(retained.indicator_rect, layout.indicator_rect);
    assert_eq!(widget.cursor_position, cursor);
    assert_eq!(Widget::<()>::focused_rect(&widget), Some(bounds));
    assert!(widget.focused && widget.focus_visible && widget.hovered && widget.click.is_pressed());
    assert_eq!(widget.placeholder, "module.replacement");

    assert_eq!(
        widget.style.colors.fill,
        Appearance::Light.dropdown_style().colors.fill
    );

    handle.set_selected(Some(2));
    assert_eq!(widget.handle.selected_index(), Some(2));
}
