//! Windowless segmented-control construction, input and paint checks.
//!
//! Independent UI-thread models compare explicit construction with fluent
//! style replacement. Fixtures own CPU fonts/surfaces, publish no global preferences and
//! create no native windows. Accessibility and native event policy are not covered here.

use crate::{
    ClickSettings, FrameRequest, Window,
    appearance::theme::Appearance,
    graphics::{AlphaType, ColorType, ImageInfo, surfaces, text::FontMgr},
    interaction::events::{KeyEvent, KeyLocation, PhysicalKey},
    widgets::{LabelHit, controls::segmented_control::*},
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

#[track_caller]
fn paint(widget: &mut SegmentedControl, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded segmented-control CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    Widget::<()>::draw(widget, surface.canvas(), fonts, false)
        .expect("the segmented control draws on CPU");
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new((WIDTH, HEIGHT), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

#[track_caller]
fn assert_same(
    actual: &mut SegmentedControl,
    reference: &mut SegmentedControl,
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
        physical_key: PhysicalKey::Unidentified,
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
fn primary_click_selects_only_on_release_over_the_same_segment() {
    let fonts = FontContext::new(FontMgr::new());
    let window = Window::for_widget_test();
    let handle = SegmentedControlHandle::new(ITEMS, 0);
    let mut control = SegmentedControl::new_with_style(
        handle.clone(),
        Appearance::Dark.segmented_control_style(),
    );
    Widget::<()>::layout(&mut control, &fonts, bounds()).unwrap();

    let middle = control.segment_rect(1, ITEMS.len()).center();
    let last = control.segment_rect(2, ITEMS.len()).center();
    let outside = Point::new(bounds().right, bounds().bottom + INSET);
    let button = |state, position| Event::MouseInput {
        state,
        button: MouseButton::Left,
        window: &window,
        position: Some(position),
        click_settings: ClickSettings::SINGLE,
    };

    for (release, expected) in [(outside, 0), (last, 0), (middle, 1)] {
        Widget::<()>::handle_event(&mut control, Event::PointerPosition { position: middle });
        Widget::<()>::handle_event(&mut control, button(ElementState::Pressed, middle));
        assert!(Widget::<()>::has_focus(&control));
        assert_eq!(
            handle.selected(),
            0,
            "holding the button leaves the selection"
        );

        Widget::<()>::handle_event(&mut control, button(ElementState::Released, release));
        assert_eq!(handle.selected(), expected);
    }

    // A replacement may put an entirely different choice at the pressed index.
    Widget::<()>::handle_event(&mut control, button(ElementState::Pressed, last));
    handle.set_items(["fixture.first", "fixture.second", "fixture.replacement"]);
    Widget::<()>::layout(&mut control, &fonts, bounds()).unwrap();
    let replacement = control.segment_rect(2, ITEMS.len()).center();
    Widget::<()>::handle_event(&mut control, button(ElementState::Released, replacement));
    assert_eq!(handle.selected(), 1);
}

#[test]
fn explicit_style_matches_original_measurement_paint_hover_and_keyboard_selection() {
    let fonts = FontContext::new(FontMgr::new());

    for appearance in [Appearance::Dark, Appearance::Light] {
        for open_bottom in [false, true] {
            for (items, selected) in [(&ITEMS[..], 0), (&ITEMS[..], usize::MAX), (&[][..], 0)] {
                let mut actual = SegmentedControl::new_with_style(
                    SegmentedControlHandle::new(items.iter().copied(), selected),
                    style(appearance, open_bottom),
                );

                let mut reference = SegmentedControl::new_with_style(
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
                        Event::PointerPosition {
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
                        Widget::<()>::handle_event(&mut actual, Event::KeyboardInput(&key));
                    let expected_update =
                        Widget::<()>::handle_event(&mut reference, Event::KeyboardInput(&key));
                    assert_eq!(actual_update.key_handled, !items.is_empty());
                    assert_eq!(actual_update.needs_redraw, expected_update.needs_redraw);
                    assert!(actual_update.message.is_none() && expected_update.message.is_none());

                    assert_eq!(
                        actual.handle.selected(),
                        if items.is_empty() { 0 } else { selected }
                    );

                    assert_same(&mut actual, &mut reference, &fonts);
                }

                for widget in [&mut actual, &mut reference] {
                    Widget::<()>::handle_event(widget, Event::CursorLeft);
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
                SegmentedControl::new_with_style(retained, style(Appearance::Dark, true))
            } else {
                SegmentedControl::new_with_style(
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
            Event::PointerPosition {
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
        let update =
            Widget::<()>::handle_event(&mut widget, Event::PointerPosition { position: cursor });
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

/// Distributes `natural` over `width` and returns each segment's width.
#[track_caller]
fn distributed(natural: &[f32], width: f32) -> Vec<f32> {
    let mut right_edges = vec![f32::NAN];
    distribute_widths(natural, width, &mut right_edges);
    assert_eq!(right_edges.len(), natural.len());
    assert!(natural.is_empty() || right_edges.last() == Some(&width.max(0.0)));

    let mut left = 0.0;
    right_edges
        .into_iter()
        .map(|right| {
            let width = right - left;
            left = right;
            width
        })
        .collect()
}

#[track_caller]
fn assert_widths(actual: &[f32], expected: &[f32]) {
    // The levels are sums and quotients of a few widths; anything beyond
    // float rounding is a distribution error.
    const TOLERANCE: f32 = 1e-3;

    assert!(
        actual.len() == expected.len()
            && actual
                .iter()
                .zip(expected)
                .all(|(actual, expected)| (actual - expected).abs() <= TOLERANCE),
        "segment widths {actual:?}, expected {expected:?}"
    );
}

#[test]
fn surplus_width_evens_out_the_narrowest_segments_first() {
    // Room for four equal segments as wide as the longest label.
    assert_widths(&distributed(&[60.0, 80.0, 100.0, 70.0], 480.0), &[120.0; 4]);

    // Less room: the longest label keeps its width and the others share the
    // rest equally, wider than their own labels.
    assert_widths(
        &distributed(&[60.0, 80.0, 150.0, 70.0], 390.0),
        &[80.0, 80.0, 150.0, 80.0],
    );

    // Exactly the labels' widths leaves every segment at its natural width.
    assert_widths(
        &distributed(&[60.0, 80.0, 150.0, 70.0], 360.0),
        &[60.0, 80.0, 150.0, 70.0],
    );
}

#[test]
fn missing_width_narrows_the_widest_segments_first() {
    // The longest label alone gives up the missing width.
    assert_widths(
        &distributed(&[60.0, 80.0, 150.0, 70.0], 330.0),
        &[60.0, 80.0, 120.0, 70.0],
    );

    // Once it is as narrow as the next one, both shrink together, and the
    // short labels stay whole.
    assert_widths(
        &distributed(&[60.0, 80.0, 150.0, 70.0], 270.0),
        &[60.0, 70.0, 70.0, 70.0],
    );

    // Without room for even the shortest label, all segments are equal.
    assert_widths(&distributed(&[60.0, 80.0, 150.0, 70.0], 200.0), &[50.0; 4]);

    assert_widths(&distributed(&[60.0, 80.0], 0.0), &[0.0, 0.0]);
    assert_widths(&distributed(&[60.0, 80.0], -10.0), &[0.0, 0.0]);
    assert_widths(&distributed(&[], 100.0), &[]);
}

#[test]
fn narrow_controls_keep_labels_on_one_padded_line() {
    // Paint only the labels, in opaque white, so every painted pixel is text.
    let mut style = style(Appearance::Dark, false);
    style.colors = SegmentedControlColors {
        fill_top: Color::TRANSPARENT,
        fill_bottom: Color::TRANSPARENT,
        hover_fill_top: Color::TRANSPARENT,
        hover_fill_bottom: Color::TRANSPARENT,
        selected_fill_top: Color::TRANSPARENT,
        selected_fill_bottom: Color::TRANSPARENT,
        border: Color::TRANSPARENT,
        focused_border: Color::TRANSPARENT,
        text: Color::WHITE,
        selected_text: Color::WHITE,
    };
    let padding = style.padding_x;
    let fonts = FontContext::new(FontMgr::new());
    let labels = ["Real", "A considerably longer label", "Rules"];
    let mut widget =
        SegmentedControl::new_with_style(SegmentedControlHandle::new(labels, 0), style);
    let natural = Widget::<()>::measure(&mut widget, &fonts, f32::INFINITY)
        .expect("the segmented control measures")
        .width;

    // Two thirds of the labels' width cuts the long label, which used to wrap
    // over the full segment width into lines the control has no room for.
    let bounds = Rect::from_xywh(INSET, INSET, (natural / 1.5).floor(), CONTROL_HEIGHT);
    assert!(bounds.right < WIDTH as f32);
    Widget::<()>::layout(&mut widget, &fonts, bounds).expect("the segmented control lays out");
    let segments = (0..labels.len())
        .map(|index| widget.segment_rect(index, labels.len()))
        .collect::<Vec<_>>();
    let pixels = paint(&mut widget, &fonts);

    // The short labels keep their natural width; only the long one shrinks.
    let widths = segments.iter().map(Rect::width).collect::<Vec<_>>();
    let natural_widths = &widget.segments.natural_widths;
    let whole = |index: usize| (widths[index] - natural_widths[index]).abs() <= 1e-3;
    assert!(
        whole(0) && whole(2) && widths[1] < natural_widths[1],
        "segment widths {widths:?} for labels {natural_widths:?} wide"
    );

    // Antialiasing and glyph side bearings may reach a pixel past the box
    // the text is laid out in.
    const INK_TOLERANCE: f32 = 1.0;
    let painted = |x: usize, y: usize| pixels[y * ROW_BYTES + x * 4 + 3] != 0;

    for (index, segment) in segments.iter().enumerate() {
        let clipped = LabelHit::inspect(
            segment.center(),
            &fonts,
            |hit| {
                Widget::<()>::handle_event(&mut widget, Event::InspectLabel(hit));
            },
            |anchor, text| {
                assert_eq!(anchor, *segment);
                assert_eq!(text, labels[index]);
            },
        );
        assert_eq!(clipped, index == 1);

        let columns = segment.left.floor() as usize..segment.right.ceil() as usize;
        let rows = 0..HEIGHT as usize;
        let ink = columns
            .clone()
            .filter(|&x| rows.clone().any(|y| painted(x, y)))
            .collect::<Vec<_>>();
        let (first, last) = (
            *ink.first().expect("every label paints") as f32,
            *ink.last().expect("every label paints") as f32 + 1.0,
        );

        assert!(
            first >= segment.left + padding - INK_TOLERANCE
                && last <= segment.right - padding + INK_TOLERANCE,
            "label {index} paints columns {first}..{last} in segment {segment:?}"
        );

        // One line, vertically centered: no ink in the control's top or
        // bottom quarter, where a second line or an overflow would start.
        let quarter = CONTROL_HEIGHT / 4.0;
        let outer_rows = (0..HEIGHT as usize).filter(|&y| {
            let y = y as f32 + 0.5;
            y < segment.top + quarter || y > segment.bottom - quarter
        });

        for y in outer_rows {
            assert!(
                !columns.clone().any(|x| painted(x, y)),
                "label {index} paints row {y} outside its centered line"
            );
        }
    }
}

#[test]
fn a_new_text_locale_measures_the_labels_again() {
    let fonts = FontContext::new(FontMgr::new());
    let mut widget = SegmentedControl::new_with_style(
        SegmentedControlHandle::new(["Real", "Game"], 0),
        style(Appearance::Dark, false),
    );
    Widget::<()>::layout(&mut widget, &fonts, bounds()).expect("the control lays out");
    let measured = |widget: &SegmentedControl| {
        widget
            .segments
            .fonts
            .as_ref()
            .is_some_and(|measured| measured.matches(&fonts))
    };
    assert!(measured(&widget));

    // Unchanged labels, but fallback fonts may differ for another language.
    fonts.set_locale("ja-JP");
    assert!(!measured(&widget));
    Widget::<()>::layout(&mut widget, &fonts, bounds()).expect("the control lays out");
    assert!(measured(&widget));
}
