//! Windowless segmented-control construction, captured paint and model compatibility.
//!
//! Independent UI-thread models compare explicit construction with fluent
//! style replacement. Fixtures own CPU fonts/surfaces, publish no global preferences and
//! create no native windows. Accessibility and native event policy are not covered here.

use crate::{FrameRequest, theme::Appearance, widgets::segmented_control::*};
use skia_safe::{AlphaType, ColorType, FontMgr, ImageInfo, surfaces};
use winit::{
    event::KeyEvent,
    keyboard::{KeyLocation, NativeKeyCode, PhysicalKey},
};

// Bounded logical-pixel viewport and fractional control bounds expose clipping,
// lower-border and segment-division differences without depending on a display.
const WIDTH: i32 = 480;
const HEIGHT: i32 = 96;
const ROW_BYTES: usize = WIDTH as usize * 4;
const INSET: f32 = 8.25;
const CONTROL_WIDTH: f32 = 407.5;
const CONTROL_HEIGHT: f32 = 42.25;
const MIN_HEIGHT: f32 = 41.0;
const ITEMS: [&str; 3] = ["module.first", "module.選択", "module.last"];

fn bounds() -> Rect {
    Rect::from_xywh(INSET, INSET, CONTROL_WIDTH, CONTROL_HEIGHT)
}

fn style(appearance: Appearance, open_bottom: bool) -> SegmentedControlStyle {
    let mut style = appearance.segmented_control_style();
    // Distinct logical-pixel metrics expose accidental default substitution;
    // unequal radii cover the editor's independently configured lower corners.
    style.font_size = 17.0;
    style.padding_x = 13.0;
    style.border_radius = 7.0;
    style.bottom_border_radius = if open_bottom { 0.0 } else { 3.0 };
    style.draw_bottom_border = !open_bottom;
    style.border_width = 1.5;
    style.focused_border_width = 2.5;
    style.min_height = MIN_HEIGHT;
    style
}

fn paint(widget: &mut SegmentedControlWidget, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded segmented-control CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    Widget::<()>::draw(widget, surface.canvas(), fonts, false)
        .expect("the segmented control draws on CPU");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new(
            (WIDTH, HEIGHT),
            ColorType::RGBA8888,
            AlphaType::Premul,
            None
        ),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

fn assert_same(
    actual: &mut SegmentedControlWidget,
    reference: &mut SegmentedControlWidget,
    fonts: &FontContext,
) {
    assert!(
        paint(actual, fonts) == paint(reference, fonts),
        "segmented-control paint matches the fluent replacement path"
    );
    assert_eq!(actual.handle.items(), reference.handle.items());
    assert_eq!(actual.handle.selected(), reference.handle.selected());
    assert_eq!(actual.rect, reference.rect);
    assert_eq!(actual.hovered_index, reference.hovered_index);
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
}

fn key(named: NamedKey) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
        logical_key: Key::Named(named),
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        key_without_modifiers: Key::Named(named),
        text_with_all_modifiers: None,
    }
}

#[test]
fn explicit_style_matches_original_measurement_paint_hover_and_keyboard_selection() {
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [Appearance::Dark, Appearance::Light] {
        for open_bottom in [false, true] {
            for (items, selected) in [(&ITEMS[..], 0), (&ITEMS[..], usize::MAX), (&[][..], 0)] {
                let mut actual = SegmentedControlWidget::new_with_style(
                    SegmentedControlHandle::new(items.iter().copied(), selected),
                    style(appearance, open_bottom),
                );
                let mut reference = SegmentedControlWidget::new_with_style(
                    SegmentedControlHandle::new(items.iter().copied(), selected),
                    Appearance::Dark.segmented_control_style(),
                )
                .with_style(style(appearance, open_bottom));
                let measure = Widget::<()>::measure(&mut actual, &fonts, WIDTH as f32)
                    .expect("the explicit segmented control measures");
                let expected = Widget::<()>::measure(&mut reference, &fonts, WIDTH as f32)
                    .expect("the replacement segmented control measures");
                assert_eq!(
                    (measure.width, measure.height),
                    (expected.width, expected.height)
                );
                assert_eq!(measure.height, MIN_HEIGHT);

                for widget in [&mut actual, &mut reference] {
                    assert!(widget.rect.is_empty() && widget.hovered_index.is_none());
                    assert!(!widget.focused && !widget.focus_visible);
                    Widget::<()>::layout(widget, &fonts, bounds())
                        .expect("the segmented control lays out");
                }

                assert_same(&mut actual, &mut reference, &fonts);

                for widget in [&mut actual, &mut reference] {
                    assert!(Widget::<()>::focus_first(widget));
                    let selected = widget.handle.selected();
                    let update = Widget::<()>::handle_event(
                        widget,
                        WidgetEvent::PointerPosition {
                            position: Point::new(bounds().center_x(), bounds().center_y()),
                        },
                    );
                    assert!(update.message.is_none());
                    assert_eq!(
                        widget.handle.selected(),
                        selected,
                        "pointer refresh does not select a tab"
                    );
                    assert_eq!(widget.hovered_index, (!items.is_empty()).then_some(1));
                    widget.handle.set_selected(0);
                }

                assert_same(&mut actual, &mut reference, &fonts);

                for (named, selected) in [
                    (NamedKey::ArrowRight, 1),
                    (NamedKey::ArrowRight, 2),
                    (NamedKey::ArrowRight, 2),
                    (NamedKey::ArrowLeft, 1),
                    (NamedKey::ArrowLeft, 0),
                    (NamedKey::ArrowLeft, 0),
                ] {
                    let key = key(named);
                    let actual_update =
                        Widget::<()>::handle_event(&mut actual, WidgetEvent::KeyboardInput(&key));
                    let expected_update = Widget::<()>::handle_event(
                        &mut reference,
                        WidgetEvent::KeyboardInput(&key),
                    );
                    assert_eq!(actual_update.needs_redraw, expected_update.needs_redraw);
                    assert!(actual_update.message.is_none() && expected_update.message.is_none());
                    assert_eq!(
                        actual.handle.selected(),
                        if items.is_empty() { 0 } else { selected }
                    );
                    assert_same(&mut actual, &mut reference, &fonts);
                }

                for widget in [&mut actual, &mut reference] {
                    Widget::<()>::handle_event(widget, WidgetEvent::CursorLeft);
                    assert!(Widget::<()>::clear_focus(widget));
                }

                assert_same(&mut actual, &mut reference, &fonts);
            }
        }
    }
}

#[test]
fn constructors_and_fluent_replacement_preserve_model_identity_and_mounted_state() {
    let fonts = FontContext::new(FontMgr::new());

    for explicit in [false, true] {
        let handle = SegmentedControlHandle::new(ITEMS, 1);
        let retained = handle.clone();
        let mut widget = {
            // Construction must not observe the model. A caller may already own
            // access while assembling a widget; only later widget operations read it.
            let _state = handle.0.borrow_mut();

            if explicit {
                SegmentedControlWidget::new_with_style(retained, style(Appearance::Dark, true))
            } else {
                SegmentedControlWidget::new_with_style(
                    retained,
                    Appearance::Dark.segmented_control_style(),
                )
                .with_style(style(Appearance::Dark, true))
            }
        };

        assert!(Rc::ptr_eq(&handle.0, &widget.handle.0));
        Widget::<()>::layout(&mut widget, &fonts, bounds())
            .expect("the segmented control lays out");
        Widget::<()>::focus_first(&mut widget);
        Widget::<()>::handle_event(
            &mut widget,
            WidgetEvent::PointerPosition {
                position: Point::new(bounds().center_x(), bounds().center_y()),
            },
        );
        let cursor = widget.cursor_position;
        widget = widget.with_style(style(Appearance::Light, false));
        assert!(Rc::ptr_eq(&handle.0, &widget.handle.0));
        assert_eq!(widget.handle.selected(), 1);
        assert_eq!(widget.rect, bounds());
        assert_eq!(widget.cursor_position, cursor);
        assert_eq!(widget.hovered_index, Some(1));
        assert!(widget.focused && widget.focus_visible);
        assert!(widget.style.draw_bottom_border);
        assert_eq!(
            widget.style.colors.fill_top,
            Appearance::Light.segmented_control_style().colors.fill_top
        );
        handle.set_items(["module.changed"]);
        assert_eq!(widget.handle.selected(), 0);
        assert_eq!(widget.handle.items(), ["module.changed"]);
        let update = Widget::<()>::handle_event(
            &mut widget,
            WidgetEvent::PointerPosition { position: cursor },
        );
        assert!(update.needs_redraw && update.message.is_none());
        assert_eq!(widget.hovered_index, Some(0));
        assert_eq!(widget.rect, bounds());
        assert_eq!(Widget::<()>::focused_rect(&widget), Some(bounds()));
        assert_eq!(
            Widget::<()>::frame_request(&widget),
            FrameRequest::default()
        );
    }
}
