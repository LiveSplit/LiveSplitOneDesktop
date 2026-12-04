//! Shared paint/hit rectangles and drag conversion without a controller or display.
//!
//! Styles and dimensions are explicit fixture values. Native placement, focus and
//! publication stay outside; all returned rectangles use popup-local logical units.

use crate::{
    FontContext,
    appearance::theme::{Appearance, TextScale},
    graphics::{drawing::slider::slider_value_to_x, text::FontMgr},
    popup::content::color_picker::{fields::color_picker_text_input_style, geometry::*},
    text::editor::{TextInput, TextInputCaption, measure_text_input_height},
};

#[test]
fn field_and_swatch_hits_match_rectangles_and_slider_endpoints_stay_clamped() {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let style = appearance.color_picker_style();
        let width = style.popup_width;

        for mode in [
            ColorPickerMode::Hex,
            ColorPickerMode::Rgb,
            ColorPickerMode::Hsv,
        ] {
            let geometry = ColorPickerGeometry::new(&style, width, mode);
            let height = geometry.popup_height() as f32;

            for index in 0..mode.input_count() {
                let rect = geometry.input_rect(index, width, height);

                assert_eq!(
                    geometry.hit_input(width, height, rect.center()),
                    Some(index)
                );

                assert!(rect.right <= geometry.mode_button_rect(width, height).left);
            }

            for index in 0..geometry.palette.count() {
                assert_eq!(
                    geometry.hit_swatch(
                        width,
                        height,
                        geometry.swatch_rect(index, width, height).center()
                    ),
                    Some(index)
                );
            }

            let color = PickedColor::new(crate::graphics::color::editing::ColorValue::new(
                1.0, 0.0, 0.0, 0.5,
            ));

            for (target, rect) in [
                (Channel::Saturation, geometry.gradient_rect(width, height)),
                (Channel::Hue, geometry.hue_rect(width, height)),
                (Channel::Opacity, geometry.alpha_rect(width, height)),
            ] {
                assert_eq!(
                    geometry.hit_drag_target(width, height, rect.center()),
                    Some(target)
                );
            }

            let alpha = geometry.alpha_rect(width, height);

            assert_eq!(
                geometry
                    .color_at_point(
                        width,
                        height,
                        Point::new(alpha.left - 1.0, alpha.top),
                        Channel::Opacity,
                        color
                    )
                    .color()
                    .a,
                0.0
            );

            assert_eq!(
                geometry
                    .color_at_point(
                        width,
                        height,
                        Point::new(alpha.right + 1.0, alpha.top),
                        Channel::Opacity,
                        color
                    )
                    .color()
                    .a,
                1.0
            );

            for value in [0.0, 0.25, 0.5, 1.0] {
                assert!(
                    (slider_x_to_value(alpha, slider_value_to_x(alpha, value)) - value).abs()
                        < 0.00001
                );
            }

            let gradient = geometry.gradient_rect(width, height);
            let point = Point::new(gradient.right, gradient.top);

            assert_eq!(
                geometry.color_at_point(width, height, point, Channel::Saturation, color),
                color
            );
        }
    }

    // A track narrower than the knob diameter has no movable span.
    let narrow = Rect::from_xywh(10.0, 20.0, 10.0, 5.0);

    assert_eq!(
        slider_x_to_value(narrow, slider_value_to_x(narrow, 0.75)),
        0.0
    );
}

#[test]
fn wide_palette_fills_two_rows_and_shortens_the_editor_by_one_row() {
    let style = Appearance::Dark.color_picker_style();
    let threshold = Palette::Wide.width(&style) + 2.0 * style.popup_padding;
    for (width, expected, count) in [
        (threshold - 1.0, Palette::Compact, 21),
        (threshold, Palette::Wide, 22),
    ] {
        let geometry = ColorPickerGeometry::new(&style, width, ColorPickerMode::Hex)
            .at(Point::new(12.0, 87.0));
        assert_eq!(geometry.palette, expected);
        assert_eq!(geometry.palette.count(), count);
        let height = geometry.popup_height() as f32;
        let last = geometry.swatch_rect(count - 1, width, height);
        let first = geometry.swatch_rect(0, width, height);
        assert!(last.right <= 12.0 + width - style.popup_padding);
        assert_eq!(
            geometry.hit_swatch(width, height, last.center()),
            Some(count - 1)
        );
        assert_eq!(last.bottom + style.popup_padding, 87.0 + height);
        let rows = count / expected.columns();
        assert_eq!(
            last.top - first.top,
            (rows - 1) as f32 * (style.swatch_size + style.swatch_gap)
        );
    }
    let height =
        |width| ColorPickerGeometry::new(&style, width, ColorPickerMode::Hex).popup_height();
    assert_eq!(
        height(threshold - 1.0) - height(threshold),
        f64::from(style.swatch_gap + style.swatch_size)
    );
}

#[test]
fn rgb_channel_fields_fit_three_tabular_digits_at_each_text_size() {
    let fonts = FontContext::new(FontMgr::new());
    for factor in [1.0, 1.25, 2.25, 3.0] {
        let appearance = Appearance::Dark.with_text_scale(TextScale::new(factor).unwrap());
        let style = appearance.color_picker_style();
        let geometry = ColorPickerGeometry::new(&style, style.popup_width, ColorPickerMode::Rgb);
        let field = color_picker_text_input_style(&style, false, appearance);
        let digits = TextInput::new("255".into(), true);
        let single = TextInput::new("255".into(), false);
        for index in 0..ColorPickerMode::Rgb.input_count() {
            let rect =
                geometry.input_rect(index, style.popup_width, geometry.popup_height() as f32);
            let height = |input| {
                measure_text_input_height(
                    &fonts,
                    input,
                    &field,
                    TextInputCaption::None,
                    rect.width(),
                )
            };
            assert_eq!(height(&digits), height(&single));
        }
    }
}
