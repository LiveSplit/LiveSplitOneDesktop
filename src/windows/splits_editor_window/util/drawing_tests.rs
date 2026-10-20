//! Independent pixel baselines for the editor's gradient and stroke drawing.
//!
//! These tests exercise the real helpers through small CPU surfaces, without
//! editor state, localization, fonts, native windows or global appearance. The
//! dependency's cfg(test) fixtures are intentionally not a production GUI API.

use livesplit_gui::drawing;
use std::io;

use livesplit_gui::skia_safe::{AlphaType, ColorType, ImageInfo, surfaces};

use livesplit_gui::skia_safe::{Canvas, Color, Paint, Rect, paint};

// Two eight-pixel scenes cover integer/opaque and fractional/translucent output.
// Packed RGBA premultiplied readback excludes native N32 order and row padding.
const SIDE: i32 = 8;
const ROW_BYTES: usize = SIDE as usize * 4;
const IMAGE_BYTES: usize = ROW_BYTES * SIDE as usize;

fn rasterize(mut draw: impl FnMut(&Canvas, Rect, Color, Color)) -> io::Result<Vec<u8>> {
    let mut actual = vec![0; IMAGE_BYTES * 2];
    let info = ImageInfo::new((SIDE, SIDE), ColorType::RGBA8888, AlphaType::Premul, None);

    for (index, (rect, top, bottom, background)) in [
        (
            Rect::from_xywh(1.0, 1.0, 6.0, 6.0),
            Color::from_rgb(20, 40, 80),
            Color::from_rgb(180, 120, 60),
            Color::TRANSPARENT,
        ),
        (
            Rect::from_xywh(0.75, 1.25, 6.25, 5.5),
            Color::from_argb(41, 10, 140, 250),
            Color::from_argb(209, 230, 30, 70),
            Color::from_rgb(33, 47, 59),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let mut surface = surfaces::raster_n32_premul((SIDE, SIDE))
            .ok_or_else(|| io::Error::other("editor drawing fixture allocation failed"))?;
        let canvas = surface.canvas();
        canvas.clear(background);
        draw(canvas, rect, top, bottom);
        let pixels = &mut actual[index * IMAGE_BYTES..(index + 1) * IMAGE_BYTES];

        if !canvas.read_pixels(&info, pixels, ROW_BYTES, (0, 0)) {
            return Err(io::Error::other("editor drawing fixture readback failed"));
        }
    }

    Ok(actual)
}

#[test]
fn vertical_gradient_matches_raster_baseline() -> io::Result<()> {
    let actual = rasterize(drawing::draw_vertical_gradient_rect)?;
    assert_eq!(actual.as_slice(), include_bytes!("test_data/gradient.rgba"));
    Ok(())
}

#[test]
fn rectangle_stroke_matches_raster_baseline() -> io::Result<()> {
    const STROKE_WIDTH: f32 = 1.25;
    let actual = rasterize(|canvas, rect, color, _| {
        let mut paint = Paint::default();
        paint.set_style(paint::Style::Stroke);
        paint.set_anti_alias(true);
        paint.set_color(color);
        paint.set_stroke_width(STROKE_WIDTH);
        drawing::draw_rect_stroke(canvas, rect, STROKE_WIDTH, &paint);
    })?;
    assert_eq!(actual.as_slice(), include_bytes!("test_data/stroke.rgba"));
    Ok(())
}
