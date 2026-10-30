//! Windowless hue-stop and alpha-axis checks for picker gradient painting.
//!
//! CPU surfaces verify authored stop locations, premultiplied alpha and paint
//! bounds. Small byte rounding differences are accepted; native presentation,
//! popup placement and text layout remain outside these fixtures.

use crate::popup_runtime::color_picker::render::*;
use skia_safe::{AlphaType, ColorType, ImageInfo, surfaces};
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
        None,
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
            assert!(actual.abs_diff(expected) <= BYTE_TOLERANCE);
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

    for (y, alpha) in [(2, 0_u8), (8, 128), (14, 255)] {
        let actual = pixel(&pixels, 8, y);
        assert!(actual[3].abs_diff(alpha) <= BYTE_TOLERANCE);

        for (&actual, channel) in actual.iter().zip([40_u8, 100, 200]) {
            let expected = (f32::from(channel) * f32::from(alpha) / 255.0).round() as u8;
            assert!(actual.abs_diff(expected) <= BYTE_TOLERANCE);
        }

        assert_eq!(actual, pixel(&pixels, 3, y));
    }

    Ok(())
}
