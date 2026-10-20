//! CPU-raster goldens for shared gradient and stroke drawing.
//!
//! These fixtures own fresh surfaces and explicit paint/geometry; they do not use
//! a window, font, global palette, GPU or native backend. Readback uses packed
//! RGBA premultiplied bytes so native N32 channel order and row padding cannot
//! affect the oracle. Goldens are fixed data, never rewritten by the tests.
//!
//! Each file in `test_data/` is headerless, tightly packed RGBA8888
//! premultiplied pixel data: six 8×8 images (256 bytes each, row-major from the
//! top left), one per [`scene`] in order.
//! - `gradient_aa.rgba`: the antialiased vertical gradient used by widgets.
//! - `gradient_hard.rgba`: the same scenes without antialiasing, as menu toggles
//!   draw them; this guards their hard seams.
//! - `stroke.rgba`: the rectangle stroke with the six declared stroke widths,
//!   covering fractional, hairline and oversized insets.
//!
//! A mismatch is a rendering change to investigate. Never regenerate a golden
//! just to make a test pass. The bytes come from Skia's CPU rasterizer, so they
//! say nothing about GPU or compositor output.

use crate::drawing;
use skia_safe::{AlphaType, Canvas, Color, ColorType, ImageInfo, Paint, Rect, paint, surfaces};
use std::io;

// Eight logical pixels per side leave room for fractional coverage and transformed
// clipping while keeping every fixture pixel easy to inspect in the raw goldens.
const SIDE: i32 = 8;
const ROW_BYTES: usize = SIDE as usize * 4;
const IMAGE_BYTES: usize = ROW_BYTES * SIDE as usize;
const CASES: usize = 6;

fn scene(canvas: &Canvas, index: usize) -> (Rect, Color, Color) {
    canvas.clear(Color::TRANSPARENT);

    match index {
        0 => (
            Rect::from_xywh(1.0, 1.0, 6.0, 6.0),
            Color::from_rgb(20, 40, 80),
            Color::from_rgb(180, 120, 60),
        ),
        1 => {
            canvas.clear(Color::from_rgb(33, 47, 59));
            (
                Rect::from_xywh(0.75, 1.25, 6.25, 5.5),
                Color::from_argb(41, 10, 140, 250),
                Color::from_argb(209, 230, 30, 70),
            )
        }
        2 => {
            canvas.clip_rect(Rect::from_xywh(2.25, 1.75, 4.5, 4.75), None, false);
            (
                Rect::from_xywh(1.25, 0.5, 5.0, 7.0),
                Color::from_argb(0, 240, 10, 80),
                Color::from_argb(155, 20, 180, 220),
            )
        }
        3 => {
            canvas.translate((0.5, 1.25));
            canvas.scale((1.5, 1.25));
            canvas.clip_rect(Rect::from_xywh(1.0, 0.5, 2.5, 2.5), None, true);
            (
                Rect::from_xywh(0.0, 0.0, 4.0, 3.5),
                Color::from_argb(190, 210, 60, 25),
                Color::from_argb(75, 25, 90, 230),
            )
        }
        4 => (Rect::from_xywh(1.0, 3.0, 6.0, 0.0), Color::RED, Color::BLUE),
        5 => (
            Rect::from_xywh(5.0, 5.0, -3.0, -2.0),
            Color::RED,
            Color::BLUE,
        ),
        _ => unreachable!("the fixture loop visits exactly the six declared scenes"),
    }
}

fn rasterize(mut draw: impl FnMut(&Canvas, Rect, Color, Color, usize)) -> io::Result<Vec<u8>> {
    let mut actual = vec![0; IMAGE_BYTES * CASES];
    let info = ImageInfo::new((SIDE, SIDE), ColorType::RGBA8888, AlphaType::Premul, None);

    for index in 0..CASES {
        let mut surface = surfaces::raster_n32_premul((SIDE, SIDE))
            .ok_or_else(|| io::Error::other("drawing fixture raster allocation failed"))?;
        let canvas = surface.canvas();
        let (rect, top, bottom) = scene(canvas, index);
        draw(canvas, rect, top, bottom, index);
        let pixels = &mut actual[index * IMAGE_BYTES..(index + 1) * IMAGE_BYTES];

        if !canvas.read_pixels(&info, pixels, ROW_BYTES, (0, 0)) {
            return Err(io::Error::other("drawing fixture RGBA readback failed"));
        }
    }

    Ok(actual)
}

pub(crate) fn assert_gradient_pixels(
    mut draw: impl FnMut(&Canvas, Rect, Color, Color, bool),
    anti_alias: bool,
) -> io::Result<()> {
    let actual = rasterize(|canvas, rect, top, bottom, _| {
        draw(canvas, rect, top, bottom, anti_alias);
    })?;
    let expected: &[u8] = if anti_alias {
        include_bytes!("test_data/gradient_aa.rgba")
    } else {
        include_bytes!("test_data/gradient_hard.rgba")
    };

    assert_eq!(
        actual.as_slice(),
        expected,
        "gradient antialias={anti_alias}"
    );
    Ok(())
}

#[test]
fn rectangle_stroke_matches_raster_baseline() -> io::Result<()> {
    // Include zero/hairline and oversized widths: the helper insets by
    // half the supplied width and clamps the remaining extent before painting.
    const WIDTHS: [f32; CASES] = [2.0, 1.25, 3.0, 0.0, 8.0, 1.0];
    let actual = rasterize(|canvas, rect, color, _, index| {
        let mut paint = Paint::default();
        paint.set_style(paint::Style::Stroke);
        paint.set_anti_alias(true);
        paint.set_color(color);
        paint.set_stroke_width(WIDTHS[index]);
        drawing::draw_rect_stroke(canvas, rect, WIDTHS[index], &paint);
    })?;
    assert_eq!(actual.as_slice(), include_bytes!("test_data/stroke.rgba"));
    Ok(())
}

#[test]
fn shared_vertical_gradient_matches_raster_baseline() -> io::Result<()> {
    for anti_alias in [true, false] {
        assert_gradient_pixels(
            drawing::draw_vertical_gradient_rect_with_anti_alias,
            anti_alias,
        )?;
    }

    assert_gradient_pixels(
        |canvas, rect, top, bottom, _| {
            drawing::draw_vertical_gradient_rect(canvas, rect, top, bottom);
        },
        true,
    )
}
