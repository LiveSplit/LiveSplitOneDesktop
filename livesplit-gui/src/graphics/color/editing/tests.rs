//! Windowless conversion and notation contracts shared by picker consumers.
//!
//! Only color values participate; fonts, canvas surfaces and native services stay
//! outside these tests. Floating conversions allow single-precision roundoff.

use crate::graphics::color::editing::*;

#[test]
fn rgb_hsv_roundtrips_and_hex_notation_preserve_rgb_and_separate_alpha() {
    const EPSILON: f32 = 0.00001;

    for color in [
        ColorValue::new(0.0, 0.0, 0.0, 0.5),
        ColorValue::new(1.0, 1.0, 1.0, 0.25),
        ColorValue::new(1.0, 0.0, 0.0, 0.75),
        ColorValue::new(0.2, 0.6, 0.4, 0.8),
    ] {
        let (h, s, v) = rgb_to_hsv(color);
        let (r, g, b) = hsv_to_rgb(h, s, v);
        assert!((r - color.r).abs() < EPSILON);
        assert!((g - color.g).abs() < EPSILON);
        assert!((b - color.b).abs() < EPSILON);
    }

    assert_eq!(hsv_to_rgb(-60.0, 1.0, 1.0), hsv_to_rgb(300.0, 1.0, 1.0));
    assert_eq!(hsv_to_rgb(360.0, 1.0, 1.0), hsv_to_rgb(0.0, 1.0, 1.0));
    let color = ColorValue::new(1.0, 0.5, 0.0, 0.25);
    assert_eq!(format_hex(color), "#FF8000");
    assert_eq!(color.to_string(), "#FF800040");
    assert_eq!(color.with_alpha(0.0).to_string(), "#FF800000");
    assert_eq!(color.with_alpha(1.0).to_string(), "#FF8000");
    assert_eq!(parse_hex(" #abc "), parse_hex("#AABBCC"));
    assert_eq!(color.with_alpha(2.0).a, 1.0);
    assert_eq!(color.with_alpha(-1.0).a, 0.0);

    assert_eq!(
        color.with_rgb(-1.0, 2.0, 0.5),
        ColorValue::new(0.0, 1.0, 0.5, 0.25)
    );
}

#[test]
fn whole_color_notation_round_trips_opacity_and_rejects_partial_edits() {
    for (input, expected) in [
        (" #abc ", "#AABBCC"),
        ("fC08", "#FFCC0088"),
        ("#abcdef", "#ABCDEF"),
        ("#12345600", "#12345600"),
        ("#fedcbaff", "#FEDCBA"),
    ] {
        let color = ColorValue::from_hex(input).unwrap();
        assert_eq!(color.to_string(), expected);
        assert_eq!(ColorValue::from_hex(expected), Some(color));
    }
    for invalid in [
        "",
        "#",
        "#+ab",
        "##fff",
        "#abcd0",
        "red",
        "#12 3456",
        "#１２３",
    ] {
        assert_eq!(ColorValue::from_hex(invalid), None);
    }
    assert!(parse_hex("#abcd").is_none());
}
