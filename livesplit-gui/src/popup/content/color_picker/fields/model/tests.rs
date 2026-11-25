//! Color field notation, validation and draft/history contracts without a display.
//!
//! Fields contain editing models only. No controller, clipboard, native window,
//! font manager or global preference is constructed by these fixtures.

use crate::{graphics::color::editing::ColorValue, popup::content::color_picker::fields::model::*};

const ORIGINAL: ColorValue = ColorValue::new(0.25, 0.5, 0.75, 0.4);
// Single-precision conversion tolerance, well below a displayed byte-channel step.
const EPSILON: f32 = 0.00001;

#[track_caller]
fn close(actual: ColorValue, expected: ColorValue) {
    for (a, b) in [
        (actual.r, expected.r),
        (actual.g, expected.g),
        (actual.b, expected.b),
        (actual.a, expected.a),
    ] {
        assert!(
            (a - b).abs() < EPSILON,
            "{actual:?} differs from {expected:?}"
        );
    }
}

#[test]
fn modes_keep_channel_order_notation_and_unedited_components() {
    for (mode, captions, units, values) in [
        (
            ColorPickerMode::Rgb,
            &['R', 'G', 'B', 'A'][..],
            &["", "", "", "%"][..],
            &["64", "128", "191", "40"][..],
        ),
        (
            ColorPickerMode::Hsv,
            &['H', 'S', 'V', 'A'][..],
            &["°", "%", "%", "%"][..],
            &["210", "67", "75", "40"][..],
        ),
    ] {
        let fields = ColorInputFields::new(mode, PickedColor::new(ORIGINAL));
        assert_eq!(fields.fields().len(), values.len());

        for (index, field) in fields.fields().iter().enumerate() {
            assert_eq!(mode.input_caption(index), captions[index].to_string());
            assert_eq!(field.data.unit(), units[index]);
            assert_eq!(field.input.text(), values[index]);
            assert!(!field.data.invalid());
        }
    }

    let hex = ColorInputFields::new(ColorPickerMode::Hex, PickedColor::new(ORIGINAL));
    assert_eq!(hex.fields()[0].input.text(), "#4080BF");
    assert_eq!(hex.fields()[1].input.text(), "40");
    assert_eq!(ColorPickerMode::Hex.input_caption(0), "HEX");
    assert_eq!(ColorPickerMode::Hex.next(), ColorPickerMode::Rgb);
    assert_eq!(ColorPickerMode::Rgb.next(), ColorPickerMode::Hsv);
    assert_eq!(ColorPickerMode::Hsv.next(), ColorPickerMode::Hex);

    for (channel, text, expected) in [
        (
            ColorChannel::Red,
            "255",
            ColorValue::new(1.0, 0.5, 0.75, 0.4),
        ),
        (
            ColorChannel::Green,
            "0",
            ColorValue::new(0.25, 0.0, 0.75, 0.4),
        ),
        (
            ColorChannel::Blue,
            "127.5",
            ColorValue::new(0.25, 0.5, 0.5, 0.4),
        ),
        (
            ColorChannel::Slider(Channel::Opacity),
            "25%",
            ColorValue::new(0.25, 0.5, 0.75, 0.25),
        ),
        (
            ColorChannel::Slider(Channel::Hue),
            "360°",
            ColorValue::new(0.75, 0.25, 0.25, 0.4),
        ),
        (
            ColorChannel::Slider(Channel::Saturation),
            "0%",
            ColorValue::new(0.75, 0.75, 0.75, 0.4),
        ),
        (
            ColorChannel::Slider(Channel::Brightness),
            "0%",
            ColorValue::new(0.0, 0.0, 0.0, 0.4),
        ),
        (
            ColorChannel::Hex,
            " #aBc ",
            ColorValue::new(170.0 / 255.0, 187.0 / 255.0, 204.0 / 255.0, 0.4),
        ),
    ] {
        close(
            channel
                .parse(PickedColor::new(ORIGINAL), text)
                .expect("the channel fixture is valid")
                .color(),
            expected,
        );
    }
}

#[test]
fn channel_limits_and_invalid_drafts_return_validation_without_a_color_effect() {
    for (channel, max, above) in [
        (ColorChannel::Red, "255", "255.1"),
        (ColorChannel::Green, "255", "256"),
        (ColorChannel::Blue, "255", "999"),
        (ColorChannel::Slider(Channel::Opacity), "100%", "100.1%"),
        (ColorChannel::Slider(Channel::Hue), "360°", "360.1°"),
        (ColorChannel::Slider(Channel::Saturation), "100%", "101%"),
        (ColorChannel::Slider(Channel::Brightness), "100%", "999%"),
    ] {
        assert!(channel.parse(PickedColor::new(ORIGINAL), "0").is_some());
        assert!(channel.parse(PickedColor::new(ORIGINAL), max).is_some());

        for invalid in [above, "", "..", "1.2.3", "-1", "70%%", "1x2", "NaN", "∞"] {
            assert!(
                channel.parse(PickedColor::new(ORIGINAL), invalid).is_none(),
                "{invalid:?} must be invalid"
            );
        }
    }

    for invalid in ["", "#12", "#1234", "#12345678", "#gggggg"] {
        assert!(
            ColorChannel::Hex
                .parse(PickedColor::new(ORIGINAL), invalid)
                .is_none()
        );
    }
}

#[test]
fn numeric_drafts_parse_the_whole_spelling_and_keep_it_while_focused() {
    let mut color = PickedColor::new(ORIGINAL);
    let mut fields = ColorInputFields::new(ColorPickerMode::Rgb, color);

    for (draft, red) in [
        ("-1", None),
        ("1e2", Some(100.0)),
        ("1e", None),
        ("+1,25e2", Some(125.0)),
        ("1e3", None),
        ("12%3", None),
    ] {
        fields.fields_mut()[0].input.replace_text(draft);
        let edit = fields.parsed_edit(0, color);
        assert_eq!(
            edit.map(|c| c.color().r),
            red.map(|r| r / RGB_SCALE),
            "{draft}"
        );
        if let Some(next) = edit {
            color = next;
        }

        // The picker resynchronizes all channels after input. Keep an
        // incomplete exponent editable, and keep the user's notation even
        // when the value could already be displayed as a rounded integer.
        fields.synchronize(color, Some(0));
        let field = &fields.fields()[0];
        assert_eq!(field.input.text(), draft);
        assert_eq!(field.data.invalid(), red.is_none());
    }
}

// Compositions and undo history belong to the portable engine's model.
#[cfg(not(native_text))]
#[test]
fn focused_invalid_drafts_keep_selection_composition_and_history_while_other_fields_follow_color() {
    const REPLACEMENT: ColorValue = ColorValue::new(1.0, 0.5, 0.0, 0.8);

    for mode in [
        ColorPickerMode::Hex,
        ColorPickerMode::Rgb,
        ColorPickerMode::Hsv,
    ] {
        let mut fields = ColorInputFields::new(mode, PickedColor::new(ORIGINAL));
        let initial = fields.fields()[0].input.text().to_owned();
        let draft = "invalid.中";
        let input = &mut fields.fields_mut()[0].input;
        input.select_all();
        input.replace_selection(draft);
        input.set_selection(0, "invalid".len());
        input.set_preedit("あ".to_owned(), Some((0, 0)));
        let selection = input.selection_range();
        assert!(fields.parsed_edit(0, PickedColor::new(ORIGINAL)).is_none());
        assert!(fields.synchronize(PickedColor::new(REPLACEMENT), Some(0)));
        let field = &fields.fields()[0];
        assert_eq!(field.input.text(), draft);
        assert_eq!(field.input.selection_range(), selection);

        assert_eq!(
            field
                .input
                .preedit()
                .expect("composition survives sync")
                .text,
            "あ"
        );

        assert!(field.data.invalid());
        let alpha = fields.fields().last().expect("every mode has alpha");
        assert_eq!(alpha.input.text(), "80");
        assert!(!alpha.data.invalid());

        let input = &mut fields.fields_mut()[0].input;
        input.clear_preedit();
        assert!(input.undo());
        assert_eq!(input.text(), initial);
        assert!(input.redo());
        assert_eq!(input.text(), draft);
        assert!(fields.synchronize(PickedColor::new(REPLACEMENT), None));
        assert!(!fields.fields()[0].data.invalid());
        assert_ne!(fields.fields()[0].input.text(), draft);
        assert!(fields.fields_mut()[0].input.undo());
        assert_eq!(fields.fields()[0].input.text(), draft);
    }
}

#[test]
fn gray_and_black_keep_the_chosen_hsv_coordinates_and_exact_alpha() {
    let black = PickedColor::new(ColorValue::new(0.0, 0.0, 0.0, 0.34567));
    let green = ColorChannel::Slider(Channel::Hue)
        .parse(black, "120°")
        .unwrap();
    let saturated = ColorChannel::Slider(Channel::Saturation)
        .parse(green, "100%")
        .unwrap();
    assert_eq!(saturated.color(), black.color());
    assert_eq!(ColorChannel::Slider(Channel::Hue).format(saturated), "120");
    let visible = ColorChannel::Slider(Channel::Brightness)
        .parse(saturated, "80,5%")
        .unwrap();
    close(visible.color(), ColorValue::new(0.0, 0.805, 0.0, 0.34567));
    let mut fields = ColorInputFields::new(ColorPickerMode::Rgb, visible);
    assert_eq!(fields.parsed_edit(1, visible), Some(visible));
    assert_eq!(fields.parsed_edit(3, visible), Some(visible));
}
