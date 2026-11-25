//! CPU comparisons between rich-link fragments and ordinary Link controls.
//!
//! Fixtures own fonts, geometry and raster surfaces; they never open windows,
//! fetch images or invoke link destinations. Comparing the actual paragraph with
//! ordinary controls catches a second focus renderer, including wrapped gaps.

use crate::{
    FontContext, PopupCommandQueue,
    appearance::theme::Appearance,
    graphics::{AlphaType, Canvas, Color, ColorType, ImageInfo, Rect, surfaces, text::FontMgr},
    text::markdown::Document,
    widgets::{
        Event, Link, LinkStyle, MarkdownImageHandle, Widget,
        content::markdown::{link_area::Action, paragraph::ParagraphView},
    },
};
use std::sync::Arc;

// Leave space outside all paragraph edges so an outward/centered stroke cannot
// be hidden by the surface clip. Two-times scale still uses a small CPU surface.
const LOGICAL_SIDE: i32 = 300;
const PIXEL_BYTES: usize = 4;

#[track_caller]
fn pixels(scale: f32, draw: impl FnOnce(&Canvas)) -> Vec<u8> {
    let side = (LOGICAL_SIDE as f32 * scale).ceil() as i32;
    let mut surface = surfaces::raster_n32_premul((side, side)).unwrap();
    let canvas = surface.canvas();
    canvas.clear(Color::TRANSPARENT);
    canvas.scale((scale, scale));
    draw(canvas);

    let row_bytes = side as usize * PIXEL_BYTES;
    let mut pixels = vec![0; row_bytes * side as usize];
    assert!(canvas.read_pixels(
        &ImageInfo::new((side, side), ColorType::RGBA8888, AlphaType::Premul),
        &mut pixels,
        row_bytes,
        (0, 0),
    ));
    pixels
}

#[track_caller]
fn reference_link(canvas: &Canvas, fonts: &FontContext, style: &LinkStyle, rect: Rect) {
    // An empty label isolates the normal Link's outline without painting a
    // second copy of the paragraph's glyphs or image alternative text.
    let mut link = Link::with_style(
        Action {
            label: String::new(),
            address: "https://example.org/".into(),
            message: (),
        },
        style.clone(),
    );
    assert!(link.focus_first());
    link.layout(fonts, rect).unwrap();
    link.draw(canvas, fonts, false).unwrap();
}

#[test]
fn rich_links_use_the_ordinary_link_outline_for_each_padded_fragment() {
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();

    for appearance in [Appearance::Dark, Appearance::Light] {
        for custom in [false, true] {
            let mut style = appearance.markdown_style();

            if custom {
                // Caller-supplied metrics must survive both link presentations;
                // a hard-coded default renderer would pass only the first case.
                style.link.border_radius = 7.0;
                style.link.focused_border_width = 3.5;
                style.link.padding_x = 4.0;
                style.link.padding_y = 2.0;
            }

            for (source, width, wraps) in [
                ("[ordinary](https://example.org)", 220.0, false),
                (
                    "[a link that wraps over several separate lines](https://example.org)",
                    96.0,
                    true,
                ),
                (
                    "[![alternative](https://example.org/missing.png)](https://example.org)",
                    220.0,
                    false,
                ),
            ] {
                let mut view = ParagraphView::new(
                    Arc::new(Document::parse(source)),
                    0,
                    MarkdownImageHandle::default(),
                    style.clone(),
                    &queue.producer(),
                    &mut |_, _| (),
                );
                let height = view.measure(&fonts, width).unwrap().height;
                view.layout(&fonts, Rect::from_xywh(20.0, 20.0, width, height))
                    .unwrap();
                assert_eq!(view.children.len(), 1);

                let fragments = {
                    let geometry = view.geometry[0].borrow();
                    geometry
                        .fragments
                        .iter()
                        .map(|rect| {
                            rect.with_offset(geometry.origin)
                                .with_outset((style.link.padding_x, style.link.padding_y))
                        })
                        .collect::<Vec<_>>()
                };
                assert!(!fragments.is_empty());
                assert_eq!(fragments.len() > 1, wraps);

                // A host is allowed to clip to the paragraph's measured bounds.
                // Padding must be reserved by layout, not borrowed from an
                // unclipped neighbor; otherwise entire side strokes disappear.
                for fragment in &fragments {
                    assert!(
                        view.rect.contains(*fragment),
                        "{source}: {fragment:?} outside {:?}",
                        view.rect
                    );
                }

                let shapes = view.shapes;

                for scale in [1.0, 1.25, 2.0] {
                    let expected = pixels(scale, |canvas| {
                        canvas.clip_rect(view.rect, true);
                        view.draw(canvas, &fonts, false).unwrap();

                        for rect in &fragments {
                            reference_link(canvas, &fonts, &style.link, *rect);
                        }
                    });
                    assert!(view.focus_first());
                    let actual = pixels(scale, |canvas| {
                        canvas.clip_rect(view.rect, true);
                        view.draw(canvas, &fonts, false).unwrap();
                    });
                    assert_eq!(actual, expected, "{source}, scale {scale}, custom {custom}");

                    // Blur must retire the decoration without reshaping or
                    // retaining an outline owned independently by the paragraph.
                    view.handle_event(Event::WindowFocused(false));
                    assert!(!view.has_focus());
                    assert_eq!(view.shapes, shapes);
                }
            }
        }
    }
}
