//! Windowless geometry contracts for text controls, trailing units and IME paint.
//!
//! Fixtures supply logical bounds and fonts. Native event delivery is outside
//! these tests; focus and caret visibility may change paint without shifting the
//! hit targets or the matching IME anchor. Canvas clip/save state must survive.

use crate::{
    appearance::theme::Appearance,
    graphics::{surfaces, text::FontMgr},
    text::editor::{
        SelectionAppearance, TextInputCaption, TextInputContent, TextInputSpinButtons,
        TextInputSpinDirection, TextInputStatusMark, layout::geometry::ControlSections, render::*,
    },
};

// Logical pixels; fractional origins exercise independent control-edge snapping.
const OUTER: (f32, f32, f32, f32) = (10.25, 20.25, 200.0, 40.0);
const SURFACE_SIZE: (i32, i32) = (320, 160);

fn style() -> TextInputStyle {
    let mut style = Appearance::Dark.text_input_style(12.0);
    style.padding_x = 8.0;
    style.padding_y = 4.0;
    style.border_width = 1.0;
    style.focused_border_width = 4.0;
    style
}

fn props() -> TextInputProps<'static> {
    TextInputProps {
        caption: TextInputCaption::None,
        inline_preview: None,
        trailing_text: "",
        spin_buttons: None,
        suggestion_button: false,
        status: None,
        trailing_button_width: 0.0,
        outer_rect: Rect::from_xywh(OUTER.0, OUTER.1, OUTER.2, OUTER.3),
        selection: SelectionAppearance::new(false, true),
        focused: false,
        caret_visible: false,
    }
}

#[track_caller]
fn rasterize(
    fonts: &FontContext,
    input: &mut TextInput,
    style: &TextInputStyle,
    props: TextInputProps<'_>,
) -> (TextInputLayout, Vec<u8>) {
    let mut surface = surfaces::raster_n32_premul(SURFACE_SIZE)
        .expect("the bounded text-input fixture surface allocates");
    let canvas = surface.canvas();
    canvas.clear(Color::TRANSPARENT);

    canvas.clip_rect(
        Rect::from_wh(SURFACE_SIZE.0 as f32, SURFACE_SIZE.1 as f32),
        true,
    );

    let save_count = canvas.save_count();
    let clip_bounds = canvas.local_clip_bounds();
    let layout = draw_text_input(canvas, fonts, input, style, props);
    assert_eq!(canvas.save_count(), save_count);
    assert_eq!(canvas.local_clip_bounds(), clip_bounds);
    let pixels = surface
        .peek_pixels()
        .expect("the CPU fixture exposes pixels")
        .bytes()
        .expect("the CPU fixture has readable backing storage")
        .to_vec();
    (layout, pixels)
}

#[test]
fn rtl_field_value_aligns_with_the_visible_field_at_both_shaping_widths() {
    use crate::graphics::text::{RectHeightStyle, RectWidthStyle, TextDirection};

    let fonts = FontContext::new(FontMgr::new());
    let style = style();
    for multiline in [false, true] {
        let mut input = TextInput::new("שלום".into(), multiline);
        input.set_writing_direction(Some(TextDirection::RTL));
        let frame = prepare::prepare(&fonts, &mut input, &style, props());
        let boxes = frame.text.paragraph.get_rects_for_range(
            0..4,
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        let right = boxes.iter().map(|b| b.rect.right).reduce(f32::max).unwrap();
        let gap = frame.geometry.bounds.right - (frame.geometry.origin.x + right);
        assert!(
            gap.abs() <= style.caret_width + 1.0,
            "multiline={multiline}, gap={gap}"
        );
    }
}

#[test]
fn multiline_field_aligns_paragraphs_independently_until_overridden() {
    use crate::graphics::text::TextDirection::{LTR, RTL};

    let fonts = FontContext::new(FontMgr::new());
    let mut input = TextInput::new("English\nשלום 12\n123\n(مرحبا)\nEnglish".into(), true);
    for (override_direction, expected) in [
        (None, [LTR, RTL, LTR, RTL, LTR]),
        (Some(RTL), [RTL; 5]),
        (Some(LTR), [LTR; 5]),
    ] {
        input.set_writing_direction(override_direction);
        let frame = prepare::prepare(&fonts, &mut input, &style(), props());
        let paragraph = &frame.text.paragraph;
        let lines = paragraph.get_line_metrics();
        assert_eq!(lines.len(), expected.len());
        for (index, (line, direction)) in lines.iter().zip(expected).enumerate() {
            let gap = match direction {
                LTR => line.left,
                RTL => f64::from(paragraph.max_width()) - line.left - line.width,
            };
            assert!(gap.abs() <= 1.0, "line {index}, {direction:?}: gap={gap}");
        }
    }
}

#[cfg(not(native_text))]
#[test]
fn unicode_separators_paint_as_spaces_with_chromes_run_order_and_line_edges() {
    use crate::{
        graphics::text::{RectHeightStyle, RectWidthStyle},
        text::paragraph::{LineEdge, WrapSpace, line_edge},
    };
    let fonts = FontContext::new(FontMgr::new());
    for (text, order, home, end) in [
        ("אב\u{2028}abc", &[3, 4, 5, 2, 1, 0][..], 0, 6),
        ("אב\u{2029}abc", &[2, 1, 0, 3, 4, 5], 0, 3),
        ("אב\u{2029}ab\u{2029}הו", &[2, 1, 0, 3, 4, 5, 7, 6], 6, 3),
    ] {
        let mut input = TextInput::new(text.into(), true);
        let frame = prepare::prepare(&fonts, &mut input, &style(), props());
        let paragraph = &frame.text.paragraph;
        assert_eq!(paragraph.line_number(), 1);
        let mut last = None;
        for &unit in order {
            let rects = paragraph.get_rects_for_range(
                unit..unit + 1,
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            );
            let rect = rects[0].rect;
            assert!(
                rect.width() > 0.0 && last.is_none_or(|x| rect.left > x),
                "{text:?} at {unit}: {rect:?}, previous {last:?}"
            );
            last = Some(rect.left);
        }
        for (edge, expected) in [(LineEdge::Start, home), (LineEdge::End, end)] {
            let offset = line_edge(paragraph, text, 0, edge, WrapSpace::Kept)
                .unwrap()
                .offset;
            assert_eq!(text[..offset].encode_utf16().count(), expected);
        }
    }
}

#[cfg(not(native_text))]
#[test]
fn arrow_keys_paint_the_same_bidi_run_edges_as_chromium() {
    use crate::{
        graphics::{Point, text::TextDirection},
        text::editor::Movement,
    };

    // Measure both the stored offset and the painted position. At a bidi
    // junction two different physical edges can represent the same offset.
    // These are the offsets in screen order from caret pixels in Chromium
    // with the default bidi settings. Comparing order keeps the test independent of font metrics.
    let fonts = FontContext::new(FontMgr::new());
    let style = style();
    for (text, direction, visual) in [
        (
            "abc אבג def",
            TextDirection::RTL,
            &[11, 9, 10, 8, 7, 6, 5, 4, 3, 1, 2, 0][..],
        ),
        (
            "אבג abc דהו",
            TextDirection::LTR,
            &[0, 2, 1, 3, 4, 5, 6, 7, 8, 10, 9, 11],
        ),
        ("aקל12יםd", TextDirection::LTR, &[0, 1, 6, 3, 4, 5, 2, 7, 8]),
        ("abc", TextDirection::RTL, &[3, 1, 2, 0]),
    ] {
        let mut input = TextInput::new(text.into(), false);
        input.set_writing_direction(Some(direction));
        let frame = prepare::prepare(&fonts, &mut input, &style, props());
        let layout = frame.into_layout(props().outer_rect, &style);
        let bounds = layout.text_bounds();
        let hit = layout.hit_test(&input, Point::new(bounds.left, bounds.center_y()));
        input.set_caret(hit.text_index, false);
        input.set_caret_affinity(hit.affinity);

        // Chrome maps a click in the empty area left of an RTL input to the
        // logical end, even when its final word is Latin. The next Left
        // must stay at that same offset and painted edge.
        let edge = if direction == TextDirection::RTL {
            text.len()
        } else {
            0
        };
        assert_eq!(input.display_caret(), Some(edge));
        let clicked = layout.caret_rect(&input).unwrap();
        input.move_character(Movement::Left, false, layout.paragraph_for(text));
        assert_eq!(input.display_caret(), Some(edge));
        assert_eq!(layout.caret_rect(&input).unwrap(), clicked);

        for key in [Movement::Right, Movement::Left] {
            let forward = (key == Movement::Right) == (direction == TextDirection::LTR);
            let mut stops = Vec::new();
            for step in 0..visual.len() {
                let offset = input.display_caret().unwrap();
                let index = text[..offset].chars().count();
                assert_eq!(
                    index,
                    if forward {
                        step
                    } else {
                        visual.len() - 1 - step
                    }
                );
                let x = layout.caret_rect(&input).unwrap().left;
                let frame = prepare::prepare(&fonts, &mut input, &style, props());
                assert_eq!(frame.caret.unwrap().rect.left, x.round());
                stops.push((index, x));
                input.move_character(key, false, layout.paragraph_for(text));
            }
            assert_eq!(
                layout.caret_rect(&input).unwrap().left,
                stops.last().unwrap().1
            );
            stops.sort_by(|a, b| a.1.total_cmp(&b.1));
            assert!(
                stops.windows(2).all(|s| s[0].1 < s[1].1),
                "{text}: {stops:?}"
            );
            assert_eq!(
                stops.iter().map(|s| s.0).collect::<Vec<_>>(),
                visual,
                "{text}"
            );
        }
    }
}

#[cfg(not(native_text))]
#[test]
fn field_uses_the_first_glyph_on_the_new_visual_line() {
    use crate::graphics::text::{RectHeightStyle, RectWidthStyle};
    use crate::text::boundaries::utf16_to_utf8;
    let text = "abc def ghi jkl mno pqr stu vwx yz\nabc אבג";
    let mut input = TextInput::new(text.into(), true);
    let fonts = FontContext::new(FontMgr::new());
    let mut props = props();
    props.outer_rect = Rect::from_wh(90.0, 170.0);
    let frame = prepare::prepare(&fonts, &mut input, &style(), props);
    let lines = frame.text.paragraph.get_line_metrics();
    assert!(lines.len() > 2);
    for line in &lines[1..] {
        let unit = line.start_index;
        input.set_caret(utf16_to_utf8(text, unit), false);
        let caret = prepare::prepare(&fonts, &mut input, &style(), props)
            .caret
            .unwrap()
            .rect;
        let glyphs = frame.text.paragraph.get_rects_for_range(
            unit..unit + 1,
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
        );
        let glyph = glyphs[0].rect.with_offset(frame.geometry.origin);
        assert!(
            (caret.left - glyph.left).abs() <= 1.0
                && caret.top <= glyph.center_y()
                && glyph.center_y() <= caret.bottom,
            "{unit}: {caret:?} vs {glyph:?}"
        );
    }
}

#[cfg(win32_backend)]
#[test]
fn text_services_reports_the_visible_side_of_a_wrapped_caret() {
    use crate::{graphics::text::Affinity, text::boundaries::utf16_to_utf8};

    let text = "abc אבג def ghi jkl mno pqr stu";
    let fonts = FontContext::new(FontMgr::new());
    let style = style();
    let mut input = TextInput::new(text.into(), true);
    let mut props = props();
    props.outer_rect = Rect::from_wh(90.0, 170.0);
    let frame = prepare::prepare(&fonts, &mut input, &style, props);
    let wrap = frame.text.paragraph.get_line_metrics()[1].start_index;
    let layout = frame.into_layout(props.outer_rect, &style);
    input.set_caret(utf16_to_utf8(text, wrap), false);

    // Both positions have the same TSF offset. Crossing the soft wrap
    // moves the candidate window to the other line without a text edit.
    let [(first_top, first_layout), (next_top, next_layout)] =
        [Affinity::Upstream, Affinity::Downstream].map(|affinity| {
            input.set_caret_affinity(affinity);
            let visible = layout.caret_rect(&input).unwrap();
            let (reported, _) = layout.range_bounds(&input, wrap..wrap, None);
            assert_eq!(reported, visible);
            (reported.top, layout.range_layout(&input, None))
        });
    assert!(first_top < next_top);
    assert!(first_layout != next_layout);
}

#[cfg(not(native_text))]
#[test]
fn cached_bidi_carets_use_the_displayed_snapshot_and_conceal_masked_runs() {
    use crate::{graphics::text::TextDirection, text::boundaries::grapheme_boundaries};

    let fonts = FontContext::new(FontMgr::new());
    let style = style();
    let mut input = TextInput::new("abc אבג".into(), false);
    input.set_writing_direction(Some(TextDirection::RTL));
    input.set_caret(0, false);
    let layout = prepare::prepare(&fonts, &mut input, &style, props())
        .into_layout(props().outer_rect, &style);
    let before = layout.caret_rect(&input).unwrap();
    input.set_text_and_reset_history("x".into());
    input.set_caret(0, false);
    assert_eq!(layout.caret_rect(&input).unwrap(), before);

    let secret = "אבג abc";
    input.set_text_and_reset_history(secret.into());
    input.set_secret(true);
    let layout = prepare::prepare(&fonts, &mut input, &style, props())
        .into_layout(props().outer_rect, &style);
    let mut previous = None;
    for offset in grapheme_boundaries(secret) {
        input.set_caret(offset, false);
        let x = layout.caret_rect(&input).unwrap().left;
        assert!(
            previous.is_none_or(|left| left < x),
            "masked offset {offset}, x={x}"
        );
        previous = Some(x);
    }
}

// Caret painting belongs to the portable editing engine.
#[cfg(not(native_text))]
#[test]
fn preferred_caret_width_paints_at_the_receiving_canvases_scale() {
    use crate::appearance::theme::CaretWidth;

    let fonts = FontContext::new(FontMgr::new());
    // A CPU surface large enough for the existing fixture at twice its logical
    // size. Compare blink on/off to isolate the caret from all control chrome.
    const PIXELS: (i32, i32) = (640, 320);

    for width in [1, 8] {
        let style = Appearance::Dark
            .with_caret_width(CaretWidth::new(width).unwrap())
            .text_input_style(12.0);

        for scale in [1.0, 1.25, 2.0] {
            let mut input = TextInput::new(String::new(), false);
            let mut frames = Vec::new();

            for visible in [false, true] {
                let mut surface = surfaces::raster_n32_premul(PIXELS).unwrap();
                let canvas = surface.canvas();
                canvas.clear(Color::TRANSPARENT);
                canvas.scale((scale, scale));

                let layout = draw_text_input(
                    canvas,
                    &fonts,
                    &mut input,
                    &style,
                    TextInputProps {
                        selection: SelectionAppearance::new(true, true),
                        focused: true,
                        caret_visible: visible,
                        ..props()
                    },
                );

                assert_eq!(layout.ime_cursor_area().unwrap().size.0, width as f32);
                frames.push(surface.peek_pixels().unwrap().bytes().unwrap().to_vec());
            }

            let mut changed_columns = None::<(usize, usize)>;

            for (index, (off, on)) in frames[0]
                .as_chunks::<4>()
                .0
                .iter()
                .zip(frames[1].as_chunks::<4>().0)
                .enumerate()
            {
                if off != on {
                    let x = index % PIXELS.0 as usize;
                    changed_columns = Some(
                        changed_columns.map_or((x, x), |(left, right)| (left.min(x), right.max(x))),
                    );
                }
            }

            let (left, right) = changed_columns.expect("a focused blinking caret paints pixels");
            let painted_width = (right - left + 1) as f32;
            // Fractional device edges can cover one extra antialiased column.
            assert!((painted_width - width as f32 * scale).abs() <= 1.0);
        }
    }
}

#[test]
fn focus_border_width_preserves_spinner_suggestion_and_inline_control_geometry() {
    let fonts = FontContext::new(FontMgr::new());
    let mut input = TextInput::new("short".to_owned(), false);
    let style = style();
    let mut spinner = props();
    spinner.spin_buttons = Some(TextInputSpinButtons {
        increment_enabled: true,
        decrement_enabled: true,
    });
    let (idle, _) = rasterize(&fonts, &mut input, &style, spinner);

    let (focused, _) = rasterize(
        &fonts,
        &mut input,
        &style,
        TextInputProps {
            selection: SelectionAppearance::new(true, true),
            focused: true,
            ..spinner
        },
    );

    // With a 12px font and 4px vertical padding, each control section is 26px:
    // a 20px button plus the 6px gap. Text keeps its separate 8px side padding.
    assert_eq!(
        idle.text_bounds(),
        Rect::from_xywh(44.25, 24.25, 132.0, 32.0)
    );

    assert_eq!(focused.text_bounds(), idle.text_bounds());

    for (position, direction) in [
        (
            Point::new(10.0, 24.0),
            Some(TextInputSpinDirection::Decrement),
        ),
        (
            Point::new(36.0, 56.0),
            Some(TextInputSpinDirection::Decrement),
        ),
        (Point::new(37.0, 30.0), None),
        (Point::new(183.0, 30.0), None),
        (
            Point::new(184.0, 24.0),
            Some(TextInputSpinDirection::Increment),
        ),
        (
            Point::new(210.0, 56.0),
            Some(TextInputSpinDirection::Increment),
        ),
        (Point::new(211.0, 30.0), None),
    ] {
        assert!(idle.spin_hit_test(position) == direction);
        assert!(focused.spin_hit_test(position) == direction);
    }

    let suggestion = TextInputProps {
        suggestion_button: true,
        status: None,
        trailing_button_width: 24.0,
        ..props()
    };

    let (idle, _) = rasterize(&fonts, &mut input, &style, suggestion);

    let (focused, _) = rasterize(
        &fonts,
        &mut input,
        &style,
        TextInputProps {
            selection: SelectionAppearance::new(true, true),
            focused: true,
            ..suggestion
        },
    );

    assert_eq!(
        idle.text_bounds(),
        Rect::from_xywh(18.25, 24.25, 134.0, 32.0)
    );

    assert_eq!(focused.text_bounds(), idle.text_bounds());

    for (position, expected) in [
        (Point::new(183.0, 30.0), false),
        (Point::new(184.0, 24.0), true),
        (Point::new(210.0, 56.0), true),
        (Point::new(211.0, 30.0), false),
    ] {
        assert_eq!(idle.suggestion_button_hit_test(position), expected);
        assert_eq!(focused.suggestion_button_hit_test(position), expected);
    }
}

#[test]
fn the_pointer_area_is_the_field_without_its_controls() {
    let fonts = FontContext::new(FontMgr::new());
    let mut input = TextInput::new("short".to_owned(), false);
    let style = style();
    let outer = props().outer_rect;
    // Each control section is 26px wide (see the test above); the caller's
    // trailing button reserves its own 24px.
    for (props, pointer) in [
        (props(), outer),
        (
            TextInputProps {
                spin_buttons: Some(TextInputSpinButtons {
                    increment_enabled: true,
                    decrement_enabled: false,
                }),
                ..props()
            },
            Rect::new(
                outer.left + 26.0,
                outer.top,
                outer.right - 26.0,
                outer.bottom,
            ),
        ),
        (
            TextInputProps {
                suggestion_button: true,
                status: None,
                trailing_button_width: 24.0,
                ..props()
            },
            Rect::new(outer.left, outer.top, outer.right - 50.0, outer.bottom),
        ),
        (
            TextInputProps {
                caption: TextInputCaption::Label("fixture.label"),
                trailing_text: "fixture.unit",
                ..props()
            },
            outer,
        ),
    ] {
        let (layout, _) = rasterize(&fonts, &mut input, &style, props);
        assert_eq!(layout.pointer_area(), pointer);
    }
}

#[test]
fn reserved_and_overlay_units_keep_the_same_end_aligned_caret_clearance() {
    let fonts = FontContext::new(FontMgr::new());
    let mut input = TextInput::new("12".to_owned(), false);
    let mut style = style();
    style.content = TextInputContent::Number;

    let props = TextInputProps {
        selection: SelectionAppearance::new(true, true),
        focused: true,
        trailing_text: "ms",
        ..props()
    };

    style.reserve_trailing_text_space = true;
    let (reserved, _) = rasterize(&fonts, &mut input, &style, props);
    style.reserve_trailing_text_space = false;
    let (overlay, _) = rasterize(&fonts, &mut input, &style, props);
    assert!(reserved.text_bounds().right < overlay.text_bounds().right);
    assert_eq!(reserved.text_bounds().left, overlay.text_bounds().left);
    let reserved_caret = reserved.ime_cursor_area().expect("the field has a caret");
    let overlay_caret = overlay.ime_cursor_area().expect("the field has a caret");
    assert_eq!(reserved_caret.position, overlay_caret.position);
    assert_eq!(reserved_caret.size, overlay_caret.size);
    assert!(overlay_caret.position.x + overlay_caret.size.0 <= reserved.text_bounds().right + 1.0);
}

#[test]
fn placeholder_inherits_the_fields_explicit_writing_direction() {
    use crate::graphics::text::TextDirection;

    let fonts = FontContext::new(FontMgr::new());
    let style = style();
    for multiline in [false, true] {
        let mut input = TextInput::new(String::new(), multiline);
        input.set_writing_direction(Some(TextDirection::RTL));
        let props = TextInputProps {
            caption: TextInputCaption::Placeholder("Search"),
            ..props()
        };
        let frame = prepare::prepare(&fonts, &mut input, &style, props);
        let TextPaint::Placeholder(hint) = &frame.paint else {
            panic!("expected a visible placeholder")
        };
        assert_eq!(hint.paragraph.direction_at_line(0), TextDirection::RTL);
    }
}

#[test]
fn labels_stay_visible_and_only_placeholder_fields_paint_a_hint_when_empty() {
    use TextInputCaption::{Label, None, Placeholder};

    let fonts = FontContext::new(FontMgr::new());
    let style = style();
    for caption in [None, Label("field"), Placeholder("hint")] {
        let props = TextInputProps { caption, ..props() };
        for value in ["", "edited"] {
            let mut input = TextInput::new(value.into(), false);
            let frame = prepare::prepare(&fonts, &mut input, &style, props);
            assert_eq!(
                frame.adornments.label.is_some(),
                matches!(caption, Label(_))
            );
            assert!(match (value, caption) {
                ("", Placeholder(_)) => matches!(frame.paint, TextPaint::Placeholder(_)),
                ("", _) => matches!(frame.paint, TextPaint::Empty),
                _ => matches!(frame.paint, TextPaint::Text { .. }),
            });
        }
    }
}

// Hit mapping belongs to the portable editing engine.
#[cfg(not(native_text))]
#[test]
fn preedit_and_caret_blink_share_ime_geometry_without_changing_unicode_hit_mapping() {
    let fonts = FontContext::new(FontMgr::new());

    for caret_width in [1.0, 8.0] {
        let mut style = style();
        style.caret_width = caret_width;

        for multiline in [false, true] {
            for composition in [None, Some(("あ", (0, 0))), Some(("あい", (0, 3)))] {
                let mut input =
                    TextInput::new("long prefix with several words é中".to_owned(), multiline);

                if let Some((text, cursor)) = composition {
                    let end = input.text().len();
                    input.set_selection(end - "中".len(), end);
                    input.set_preedit(text.to_owned(), Some(cursor));
                }

                let text = input.text().to_owned();
                let selection = input.selection_range();

                let props = TextInputProps {
                    selection: SelectionAppearance::new(true, true),
                    focused: true,
                    outer_rect: Rect::from_xywh(10.0, 10.0, 100.0, 120.0),
                    ..props()
                };

                let (hidden, hidden_pixels) = rasterize(&fonts, &mut input, &style, props);
                let scroll = input.horizontal_scroll();

                let (shown, shown_pixels) = rasterize(
                    &fonts,
                    &mut input,
                    &style,
                    TextInputProps {
                        caret_visible: true,
                        ..props
                    },
                );

                let hidden_area = hidden
                    .ime_cursor_area()
                    .expect("the input has an IME anchor");
                let shown_area = shown
                    .ime_cursor_area()
                    .expect("the input has an IME anchor");
                assert_eq!(hidden_area.position, shown_area.position);
                assert_eq!(hidden_area.size, shown_area.size);
                assert_eq!(shown_area.size.0, caret_width);

                if !multiline {
                    assert!(shown_area.position.x >= shown.text_bounds().left);
                    assert!(shown_area.position.x + caret_width <= shown.text_bounds().right);
                }

                assert_eq!(input.horizontal_scroll(), scroll);
                assert_eq!(input.text(), text);
                assert_eq!(input.selection_range(), selection);

                if multiline {
                    assert_eq!(scroll, 0.0)
                } else {
                    assert!(scroll > 0.0)
                };

                // An event-based preedit supplies its own steady cursor or
                // selection. The field's ordinary insertion point blinks.
                assert_eq!(hidden_pixels == shown_pixels, composition.is_some());

                for y in (10..130).step_by(10) {
                    for x in (10..110).step_by(5) {
                        let point = Point::new(x as f32, y as f32);
                        let before = hidden.hit_test(&input, point);
                        let after = shown.hit_test(&input, point);
                        assert_eq!(before.text_index, after.text_index);
                        assert_eq!(before.character, after.character);
                        assert!(input.text().is_char_boundary(after.character));
                        assert!(input.text().is_char_boundary(after.text_index));
                    }
                }
            }
        }
    }
}

// A native document supplies individual display runs to the portable painter.
#[cfg(not(native_text))]
#[test]
fn equally_styled_clauses_paint_separate_underlines() {
    use crate::text::editor::composition::{Clause, ClauseStyle, Cursor, Underline};

    let fonts = FontContext::new(FontMgr::new());
    let style = style();
    let line = ClauseStyle {
        underline: Underline::Solid,
        bold: false,
        target: false,
        text: None,
        background: None,
        line: Some(Color::MAGENTA),
    };
    for (words, wrap, expected) in [
        (&["私は", "日本語を", "話します"][..], false, 3),
        (&["가"][..], false, 1),
        (&["A🌲京"][..], false, 1),
        (&["אב", "גד"][..], false, 2),
        (&["Aאבa"][..], false, 1),
        (&["\u{200b}"][..], false, 0),
        (&["日本語を話します日本語を話します"][..], true, 1),
    ] {
        let mut text = String::new();
        let mut clauses = Vec::new();
        for word in words {
            let start = text.len();
            text.push_str(word);
            clauses.push(Clause {
                range: start..text.len(),
                style: line,
            });
        }

        let mut input = TextInput::new(String::new(), wrap);
        input.set_styled_preedit(text, Cursor::Caret(0), clauses);
        let mut field = props();
        if wrap {
            field.outer_rect = Rect::from_wh(70.0, 144.0);
        }
        let (_, pixels) = rasterize(&fonts, &mut input, &style, field);

        // A single antialiased underline may occupy two pixel rows. Within
        // each band, count distinct horizontal strokes on the fullest row.
        let row_counts: Vec<_> = pixels
            .as_chunks::<4>()
            .0
            .as_chunks::<{ SURFACE_SIZE.0 as usize }>()
            .0
            .iter()
            .map(|row| {
                let ink = |p: &[u8; 4]| p[0] > 160 && p[2] > 160 && p[1] < 90;
                row.chunk_by(|a, b| ink(a) == ink(b))
                    .filter(|run| ink(&run[0]))
                    .count()
            })
            .collect();
        let bands: Vec<_> = row_counts
            .chunk_by(|a, b| (*a == 0) == (*b == 0))
            .filter(|band| band[0] != 0)
            .map(|band| *band.iter().max().unwrap())
            .collect();
        if wrap {
            assert!(bands.len() > 1, "{words:?}: {bands:?}");
        } else {
            assert_eq!(
                bands.len(),
                usize::from(expected != 0),
                "{words:?}: {bands:?}"
            );
        }
        assert!(
            bands.iter().all(|count| *count == expected),
            "{words:?}: {bands:?}"
        );
    }
}

// Hit mapping belongs to the portable editing engine.
#[cfg(not(native_text))]
#[test]
fn labels_place_the_text_row_while_placeholder_and_preview_leave_hit_geometry_unchanged() {
    let fonts = FontContext::new(FontMgr::new());
    let style = style();

    for width in [40.0, 200.0] {
        for caption in [
            TextInputCaption::None,
            TextInputCaption::Label("fixture.項目"),
            TextInputCaption::Placeholder("fixture.β"),
        ] {
            for text in ["", "value"] {
                let mut input = TextInput::new(text.to_owned(), false);

                let props = TextInputProps {
                    caption,
                    selection: SelectionAppearance::new(true, true),
                    focused: true,
                    suggestion_button: true,
                    status: None,
                    outer_rect: Rect::from_xywh(10.0, 10.0, width, 100.0),
                    ..props()
                };

                let (without, without_pixels) = rasterize(&fonts, &mut input, &style, props);

                let (preview, preview_pixels) = rasterize(
                    &fonts,
                    &mut input,
                    &style,
                    TextInputProps {
                        inline_preview: Some(".completion"),
                        ..props
                    },
                );

                assert_eq!(without.text_bounds(), preview.text_bounds());
                let before = without.ime_cursor_area().expect("the field has an anchor");
                let after = preview.ime_cursor_area().expect("the field has an anchor");
                assert_eq!(before.position, after.position);
                assert_eq!(before.size, after.size);
                assert_eq!(input.text(), text);

                if matches!(caption, TextInputCaption::Label(_)) {
                    assert!(without.text_bounds().top > props.outer_rect.top + style.padding_y);
                } else {
                    assert_eq!(
                        without.text_bounds().top,
                        props.outer_rect.top + style.padding_y
                    );
                }

                if text.is_empty() {
                    // Completions require an entered prefix.
                    assert_eq!(preview_pixels, without_pixels);
                } else if width == 200.0 {
                    assert_ne!(preview_pixels, without_pixels);
                }

                for x in 10..(10 + width as i32) {
                    let point = Point::new(x as f32, without.text_bounds().top + 5.0);

                    assert_eq!(
                        without.hit_test(&input, point).text_index,
                        preview.hit_test(&input, point).text_index
                    );

                    assert_eq!(
                        without.suggestion_button_hit_test(point),
                        preview.suggestion_button_hit_test(point)
                    );
                }
            }
        }
    }
}

#[test]
fn a_status_mark_takes_the_suggestion_buttons_slot_and_leaves_the_text() {
    let fonts = FontContext::new(FontMgr::new());
    let mut input = TextInput::new("short".to_owned(), false);
    let style = style();
    let (arrow, arrow_pixels) = rasterize(
        &fonts,
        &mut input,
        &style,
        TextInputProps {
            suggestion_button: true,
            ..props()
        },
    );
    let slot = arrow.suggestion_button_rect().unwrap();
    let mut marks = Vec::new();

    for mark in [
        TextInputStatusMark::Busy { turn: 0.0 },
        TextInputStatusMark::Busy { turn: 0.25 },
        TextInputStatusMark::Failed,
    ] {
        // With or without suggestions to open, the mark replaces the arrow.
        for suggestion_button in [false, true] {
            let (layout, pixels) = rasterize(
                &fonts,
                &mut input,
                &style,
                TextInputProps {
                    suggestion_button,
                    status: Some(mark),
                    ..props()
                },
            );

            assert_eq!(layout.status_rect(), Some(slot));
            assert_eq!(layout.suggestion_button_rect(), None);
            assert!(!layout.suggestion_button_hit_test(slot.center()));
            assert_eq!(layout.text_bounds(), arrow.text_bounds());
            assert_eq!(layout.pointer_area(), arrow.pointer_area());
            assert_ne!(pixels, arrow_pixels, "{mark:?} draws instead of the arrow");
            marks.push(pixels);
        }
    }

    // A turned spinner and the warning sign each draw differently.
    assert_ne!(marks[0], marks[2]);
    assert_ne!(marks[0], marks[4]);
}

#[test]
fn a_caption_keeps_progress_above_the_value_and_dropdown() {
    let fonts = FontContext::new(FontMgr::new());
    let style = style();
    let mut input = TextInput::new("Game".into(), false);
    let labeled = TextInputProps {
        caption: TextInputCaption::Label("Game name"),
        suggestion_button: true,
        ..props()
    };
    let (ready, _) = rasterize(&fonts, &mut input, &style, labeled);
    let arrow = ready.suggestion_button_rect().unwrap();

    for suggestion_button in [false, true] {
        let field = TextInputProps {
            suggestion_button,
            ..labeled
        };
        let (idle, idle_pixels) = rasterize(&fonts, &mut input, &style, field);
        for mark in [
            TextInputStatusMark::Busy { turn: 0.25 },
            TextInputStatusMark::Failed,
        ] {
            let (layout, pixels) = rasterize(
                &fonts,
                &mut input,
                &style,
                TextInputProps {
                    status: Some(mark),
                    ..field
                },
            );
            let corner = layout.status_rect().unwrap();
            // Before the first match, and while matches are usable, the
            // spinner must be on exactly the same axis as the final arrow.
            assert_eq!(corner.center_x(), arrow.center_x());
            assert_eq!(corner.top, field.outer_rect.top);
            assert!(corner.bottom <= layout.text_bounds().top);
            assert!(layout.status_hit_test(corner.center()));
            #[cfg(not(native_text))]
            assert!(layout.drop_caret(&input, corner.center()).is_none());
            assert_eq!(layout.text_bounds(), idle.text_bounds());
            assert_eq!(
                layout.suggestion_button_rect(),
                idle.suggestion_button_rect()
            );
            assert!(!layout.suggestion_button_hit_test(corner.center()));

            // The mark is the only paint change. Its corners stay clear of
            // dividers, and the text and dropdown rows are pixel-identical.
            let mut changed = false;
            for (index, (before, after)) in idle_pixels
                .as_chunks::<4>()
                .0
                .iter()
                .zip(pixels.as_chunks::<4>().0)
                .enumerate()
            {
                if before != after {
                    let point = Point::new(
                        (index % SURFACE_SIZE.0 as usize) as f32 + 0.5,
                        (index / SURFACE_SIZE.0 as usize) as f32 + 0.5,
                    );
                    assert!(corner.contains(point) && point.x > corner.left + 1.0);
                    changed = true;
                }
            }
            assert!(changed);
        }
    }
}

#[test]
fn control_sections_reserve_the_ends_of_the_row_for_its_controls() {
    let style = style();
    let spin_buttons = Some(TextInputSpinButtons {
        increment_enabled: true,
        decrement_enabled: true,
    });

    let plain = ControlSections::new(&style, &props(), false, false);
    assert_eq!((plain.spin, plain.suggestion), (0.0, 0.0));
    assert_eq!(plain.text_left_inset(&style), style.padding_x);
    assert_eq!(plain.text_right_inset(&style), style.padding_x);
    assert_eq!(plain.trailing_controls_width(), 0.0);

    // Spin buttons take a section at each end.
    let spinner = ControlSections::new(
        &style,
        &TextInputProps {
            spin_buttons,
            ..props()
        },
        false,
        false,
    );
    assert!(spinner.spin > 0.0);
    assert_eq!(
        spinner.text_left_inset(&style),
        spinner.spin + style.padding_x
    );
    assert_eq!(
        spinner.text_right_inset(&style),
        spinner.spin + style.padding_x
    );
    assert_eq!(spinner.trailing_controls_width(), spinner.spin);

    // A multiline field has no spin or suggestion sections.
    let multiline = ControlSections::new(
        &style,
        &TextInputProps {
            spin_buttons,
            suggestion_button: true,
            ..props()
        },
        true,
        false,
    );
    assert_eq!((multiline.spin, multiline.suggestion), (0.0, 0.0));

    // The suggestion slot replaces the increment section at the right end,
    // and the caller's button reserves its width there as well. The narrow
    // row shrinks the suggestion slot (60 - 24 - 2 * 8 - 1 = 19) below the
    // spin section (20 + 6 = 26), so a right end that wrongly reserved the
    // spin section would change the insets below.
    let combined = ControlSections::new(
        &style,
        &TextInputProps {
            spin_buttons,
            suggestion_button: true,
            trailing_button_width: 24.0,
            outer_rect: Rect::from_xywh(OUTER.0, OUTER.1, 60.0, OUTER.3),
            ..props()
        },
        false,
        false,
    );
    assert_eq!((combined.spin, combined.suggestion), (26.0, 19.0));
    assert_eq!(
        combined.text_right_inset(&style),
        24.0 + combined.suggestion + style.padding_x
    );
    assert_eq!(
        combined.trailing_controls_width(),
        24.0 + combined.suggestion
    );

    // A caller's button alone brings its own padding.
    let button = ControlSections::new(
        &style,
        &TextInputProps {
            trailing_button_width: 24.0,
            ..props()
        },
        false,
        false,
    );
    assert_eq!(button.text_right_inset(&style), 24.0);
    assert_eq!(button.trailing_controls_width(), 24.0);
}

#[test]
fn a_status_mark_takes_the_suggestion_slot_only_without_a_caption_corner() {
    let style = style();
    let status = TextInputProps {
        status: Some(TextInputStatusMark::Failed),
        ..props()
    };

    let inline = ControlSections::new(&style, &status, false, false);
    assert!(inline.inline_status && inline.suggestion > 0.0);

    let cornered = ControlSections::new(&style, &status, false, true);
    assert!(!cornered.inline_status);
    assert_eq!(cornered.suggestion, 0.0);
}
