//! Independent pixel baselines for the editor's gradient and stroke drawing.
//!
//! These tests exercise the real helpers through small CPU surfaces, without
//! editor state, localization, fonts, native windows or global appearance. The
//! dependency's cfg(test) fixtures are intentionally not a production GUI API.
//!
//! `test_data/direct2d/` holds the images the Direct2D backend's software
//! rasterizer produces, used when that backend is selected. They were recorded
//! once its output was within three 8-bit steps of Skia's with identical
//! coverage; the rasterizers round antialiased edges and gradients differently.

use livesplit_gui::{
    drawing,
    graphics::{
        AlphaType, BACKEND, Backend, Canvas, Color, ColorType, ImageInfo, Paint, Rect, paint,
        surfaces,
    },
};
use std::io;

// Two eight-pixel scenes cover integer/opaque and fractional/translucent output.
// Packed RGBA premultiplied readback excludes native N32 order and row padding.
const SIDE: i32 = 8;
const PIXEL_BYTES: usize = 4;
const ROW_BYTES: usize = SIDE as usize * PIXEL_BYTES;
const IMAGE_BYTES: usize = ROW_BYTES * SIDE as usize;
// CPU gradient quantization can differ by one 8-bit RGB step across targets.
// This fixture's alpha and fully transparent pixels remain exact.
const GRADIENT_COLOR_ROUNDING_TOLERANCE: u8 = 1;

/// One rasterizer's goldens (see the module documentation).
struct Goldens {
    gradient: &'static [u8],
    stroke: &'static [u8],
}

const SKIA_GOLDENS: Goldens = Goldens {
    gradient: include_bytes!("test_data/gradient.rgba"),
    stroke: include_bytes!("test_data/stroke.rgba"),
};

const DIRECT2D_GOLDENS: Goldens = Goldens {
    gradient: include_bytes!("test_data/direct2d/gradient.rgba"),
    stroke: include_bytes!("test_data/direct2d/stroke.rgba"),
};

/// The goldens of the rasterizer the GUI was built with. The GUI decides
/// which one that is, so this crate asks it rather than repeating the
/// platform and feature conditions.
const fn goldens() -> &'static Goldens {
    match BACKEND {
        Backend::Skia => &SKIA_GOLDENS,
        Backend::Direct2D => &DIRECT2D_GOLDENS,
    }
}

#[track_caller]
fn rasterize(mut draw: impl FnMut(&Canvas, Rect, Color, Color)) -> io::Result<Vec<u8>> {
    let mut actual = vec![0; IMAGE_BYTES * 2];
    let info = ImageInfo::new((SIDE, SIDE), ColorType::RGBA8888, AlphaType::Premul);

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
    let expected = goldens().gradient;
    assert_eq!(actual.len(), expected.len());

    for (pixel, (actual, expected)) in actual
        .as_chunks::<PIXEL_BYTES>()
        .0
        .iter()
        .zip(expected.as_chunks::<PIXEL_BYTES>().0)
        .enumerate()
    {
        assert_eq!(actual[3], expected[3], "gradient alpha at {pixel}");
        let tolerance = if expected[3] == 0 {
            0
        } else {
            GRADIENT_COLOR_ROUNDING_TOLERANCE
        };

        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(actual, expected)| actual.abs_diff(*expected) <= tolerance),
            "gradient pixel {pixel}: {actual:?} vs {expected:?}"
        );
    }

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
    assert_eq!(actual.as_slice(), goldens().stroke);
    Ok(())
}
