//! Shared CPU paint fixtures for the table's private appearance consumers.
//!
//! These helpers own bounded raster storage and caller fonts, not editor workflows
//! or native resources. Callers lay out widgets explicitly so drawing cannot hide
//! a state reset through layout or synthetic pointer refresh.

use crate::windows::splits_editor_window::action::SplitsEditorAction;
use livesplit_gui::{
    FontContext,
    skia_safe::{AlphaType, Canvas, Color, ColorType, ImageInfo, Rect, surfaces},
    widgets::Widget,
};

// Accommodate the fixed header and a small two-axis scroll viewport.
pub(super) const WIDTH: i32 = 1000;
const HEIGHT: i32 = 200;
const PIXEL_BYTES: usize = 4;
const ROW_BYTES: usize = WIDTH as usize * PIXEL_BYTES;

pub(super) fn rasterize(draw: impl FnOnce(&Canvas)) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((WIDTH, HEIGHT))
        .expect("the bounded table CPU surface allocates");
    surface.canvas().clear(Color::TRANSPARENT);
    draw(surface.canvas());
    let mut pixels = vec![0; ROW_BYTES * HEIGHT as usize];
    assert!(surface.canvas().read_pixels(
        &ImageInfo::new(
            (WIDTH, HEIGHT),
            ColorType::RGBA8888,
            AlphaType::Premul,
            None
        ),
        &mut pixels,
        ROW_BYTES,
        (0, 0)
    ));
    pixels
}

pub(super) fn draw(widget: &mut impl Widget<SplitsEditorAction>, fonts: &FontContext) -> Vec<u8> {
    rasterize(|canvas| {
        widget
            .draw(canvas, fonts, false)
            .expect("the retained table widget draws on CPU")
    })
}

pub(super) fn pixel(pixels: &[u8], x: usize, y: usize) -> &[u8] {
    let offset = (y * WIDTH as usize + x) * PIXEL_BYTES;
    &pixels[offset..offset + PIXEL_BYTES]
}

pub(super) fn assert_color(pixels: &[u8], point: (usize, usize), color: Color) {
    assert_eq!(
        pixel(pixels, point.0, point.1),
        &[color.r(), color.g(), color.b(), color.a()]
    );
}

pub(super) fn layout(
    widget: &mut impl Widget<SplitsEditorAction>,
    fonts: &FontContext,
    bounds: Rect,
) {
    widget
        .layout(fonts, bounds)
        .expect("the table fixture lays out without a window");
}
