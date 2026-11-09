//! Windowless hue-stop and alpha-axis checks for picker gradient painting.
//!
//! CPU surfaces verify authored stop locations, premultiplied alpha and paint
//! bounds. Small byte rounding differences are accepted; native presentation,
//! popup placement and text layout remain outside these fixtures.

use crate::{
    graphics::{AlphaType, ColorType, ImageInfo, surfaces},
    popup_runtime::color_picker::render::*,
    theme::Appearance,
};
use std::io;

// Logical and physical units coincide. Pixel centers from 2.5 to 14.5 give six
// equal two-pixel intervals for seven hue stops, with transparent guard pixels.
const SIDE: usize = 17;
const ROW_BYTES: usize = SIDE * 4;
const RECT: Rect = Rect {
    left: 2.0,
    top: 2.0,
    right: 15.0,
    bottom: 15.0,
};
const BYTE_TOLERANCE: u8 = 2;

/// How far a pixel centered on a gradient stop (or a clamped end) may stray
/// from the stop's color. Skia samples gradients at pixel centers; Direct2D's
/// software rasterizer filters them across the pixel, which softens the kink
/// at a stop by up to 28 steps here. A stop off by even one pixel would miss
/// by over 100, so this still pins the stop positions.
#[cfg(not(all(target_os = "windows", feature = "direct2d")))]
const STOP_TOLERANCE: u8 = BYTE_TOLERANCE;
#[cfg(all(target_os = "windows", feature = "direct2d"))]
const STOP_TOLERANCE: u8 = 32;

fn rasterize(draw: impl FnOnce(&Canvas)) -> io::Result<Vec<u8>> {
    let mut surface = surfaces::raster_n32_premul((SIDE as i32, SIDE as i32))
        .ok_or_else(|| io::Error::other("picker gradient fixture allocation failed"))?;
    let canvas = surface.canvas();
    canvas.clear(Color::TRANSPARENT);
    draw(canvas);

    let info = ImageInfo::new(
        (SIDE as i32, SIDE as i32),
        ColorType::RGBA8888,
        AlphaType::Premul,
    );

    let mut pixels = vec![0; ROW_BYTES * SIDE];

    if !canvas.read_pixels(&info, &mut pixels, ROW_BYTES, (0, 0)) {
        return Err(io::Error::other("picker gradient fixture readback failed"));
    }

    Ok(pixels)
}

fn pixel(pixels: &[u8], x: usize, y: usize) -> &[u8] {
    let offset = y * ROW_BYTES + x * 4;
    &pixels[offset..offset + 4]
}

#[test]
fn picker_gradient_hue_stops_keep_their_horizontal_positions_and_paint_bounds() -> io::Result<()> {
    let colors = [
        Color::RED,
        Color::YELLOW,
        Color::GREEN,
        Color::CYAN,
        Color::BLUE,
        Color::MAGENTA,
        Color::RED,
    ];
    let positions = [
        0.0,
        1.0 / 6.0,
        2.0 / 6.0,
        3.0 / 6.0,
        4.0 / 6.0,
        5.0 / 6.0,
        1.0,
    ];
    let pixels = rasterize(|canvas| {
        draw_linear_gradient_rect(
            canvas,
            RECT,
            Point::new(2.5, 8.5),
            Point::new(14.5, 8.5),
            &colors,
            Some(&positions),
        )
    })?;

    for (index, color) in colors.into_iter().enumerate() {
        let actual = pixel(&pixels, 2 + index * 2, 8);

        for (&actual, expected) in actual.iter().zip([color.r(), color.g(), color.b(), 255]) {
            assert!(actual.abs_diff(expected) <= STOP_TOLERANCE);
        }
    }

    for (x, y) in [(1, 8), (15, 8), (8, 1), (8, 15)] {
        assert_eq!(pixel(&pixels, x, y), &[0; 4]);
    }

    Ok(())
}

#[test]
fn picker_gradient_alpha_keeps_its_vertical_axis_and_premultiplied_channels() -> io::Result<()> {
    let colors = [
        Color::from_argb(0, 40, 100, 200),
        Color::from_rgb(40, 100, 200),
    ];
    let pixels = rasterize(|canvas| {
        draw_linear_gradient_rect(
            canvas,
            RECT,
            Point::new(8.5, 2.5),
            Point::new(8.5, 14.5),
            &colors,
            Some(&[0.0, 1.0]),
        )
    })?;

    // The ends are clamped stops; the middle lies on the linear ramp.
    for (y, alpha, tolerance) in [
        (2, 0_u8, STOP_TOLERANCE),
        (8, 128, BYTE_TOLERANCE),
        (14, 255, STOP_TOLERANCE),
    ] {
        let actual = pixel(&pixels, 8, y);
        assert!(actual[3].abs_diff(alpha) <= tolerance);

        for (&actual, channel) in actual.iter().zip([40_u8, 100, 200]) {
            let expected = (f32::from(channel) * f32::from(alpha) / 255.0).round() as u8;
            assert!(actual.abs_diff(expected) <= tolerance);
        }

        assert_eq!(actual, pixel(&pixels, 3, y));
    }

    Ok(())
}

#[test]
fn mode_button_shares_the_channel_field_chrome_even_when_resting() -> io::Result<()> {
    for appearance in [Appearance::Dark, Appearance::Light] {
        let mut field =
            color_picker_text_input_style(&appearance.color_picker_style(), false, appearance);
        // Opaque, distinct colors make the fill and border measurable exactly.
        field.colors.fill = Color::from_rgb(10, 200, 30);
        field.colors.border = Color::from_rgb(200, 10, 30);
        field.border_width = 1.0;
        let hover = Color::from_rgb(40, 50, 220);
        for (hovered, fill) in [(false, [10, 200, 30, 255]), (true, [40, 50, 220, 255])] {
            let pixels = rasterize(|canvas| {
                draw_mode_toggle_button(canvas, RECT, hovered, &field, hover, Color::BLACK);
            })?;
            let rgba = |x: f32, y: f32| {
                let offset = y as usize * ROW_BYTES + x as usize * 4;
                [
                    pixels[offset],
                    pixels[offset + 1],
                    pixels[offset + 2],
                    pixels[offset + 3],
                ]
            };

            // The field's border on the straight left edge, then the pixel just
            // inside it, clear of the chevron strokes.
            assert_eq!(rgba(RECT.left, RECT.center_y()), [200, 10, 30, 255]);
            assert_eq!(rgba(RECT.left + 1.0, RECT.center_y()), fill);
        }
    }
    Ok(())
}

#[test]
fn probe_alpha_ramp() {
    let colors = [
        Color::from_argb(0, 40, 100, 200),
        Color::from_rgb(40, 100, 200),
    ];
    let pixels = rasterize(|canvas| {
        draw_linear_gradient_rect(
            canvas,
            RECT,
            Point::new(8.5, 2.5),
            Point::new(8.5, 14.5),
            &colors,
            Some(&[0.0, 1.0]),
        )
    })
    .unwrap();
    let alphas: Vec<u8> = (0..SIDE).map(|y| pixel(&pixels, 8, y)[3]).collect();
    println!("PROBE alpha {alphas:?}");
    let colors = [
        Color::RED,
        Color::YELLOW,
        Color::GREEN,
        Color::CYAN,
        Color::BLUE,
        Color::MAGENTA,
        Color::RED,
    ];
    let positions = [
        0.0,
        1.0 / 6.0,
        2.0 / 6.0,
        3.0 / 6.0,
        4.0 / 6.0,
        5.0 / 6.0,
        1.0,
    ];
    let pixels = rasterize(|canvas| {
        draw_linear_gradient_rect(
            canvas,
            RECT,
            Point::new(2.5, 8.5),
            Point::new(14.5, 8.5),
            &colors,
            Some(&positions),
        )
    })
    .unwrap();
    let hue: Vec<_> = (0..7)
        .map(|i| pixel(&pixels, 2 + i * 2, 8).to_vec())
        .collect();
    println!("PROBE hue {hue:?}");
}
