//! CPU comparisons between rich-link fragments and ordinary Link controls.
//!
//! Fixtures own fonts, geometry and raster surfaces; they never open windows,
//! fetch images or invoke link destinations. Comparing the actual paragraph with
//! ordinary controls catches a second focus renderer, including wrapped gaps.

use crate::{
    FontContext, PopupCommandQueue,
    appearance::theme::Appearance,
    graphics::{
        AlphaType, Canvas, Color, ColorType, ImageInfo, Point, Rect,
        drawing::draw_control_outline,
        surfaces,
        text::{FontMgr, FontStyle},
    },
    interaction::events::CursorIcon,
    text::markdown::Document,
    widgets::{
        Event, Link, LinkStyle, MarkdownImageHandle, Widget,
        content::{
            markdown::{link_area::Action, paragraph::ParagraphView},
            typography::build_paragraph,
        },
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

fn reference_outline(canvas: &Canvas, style: &LinkStyle, rect: Rect) {
    draw_control_outline(
        canvas,
        rect,
        style.border_radius,
        style.focused_border_width,
        style.colors.focused_border,
    );
}

#[test]
fn wrapped_links_underline_each_line_only_as_far_as_its_text() {
    let fonts = FontContext::new(FontMgr::new());
    let queue = PopupCommandQueue::new();
    let mut style = Appearance::Dark.markdown_style();
    // Match the font and suppress the standalone link's hover recoloring:
    // changing pixels now measures just the underline in either widget.
    style.body.font_size = style.link.font_size;
    style.link.colors.hover_text = style.link.colors.text;
    let width_of = |text| {
        build_paragraph(
            &fonts,
            text,
            style.link.font_size,
            style.link.font_families,
            style.link.colors.text,
            f32::INFINITY,
            FontStyle::normal(),
        )
        .longest_line()
    };
    let first = "A long link title that wraps";
    let last = "again";
    let widths = [width_of(first), width_of(last)];
    let caption = format!("{first} {last}");
    // Leave room for the wrap space, which has no visible ink at line end.
    let width = widths[0] + style.link.font_size * 0.75 + 2.0 * style.link.padding_x;
    let position = Point::new(5.0 + style.link.padding_x, 6.0 + style.link.padding_y);
    let mut standalone = Link::with_style(
        Action {
            label: caption.clone(),
            address: "https://example.org/".into(),
            message: (),
        },
        style.link.clone(),
    );
    let mut markdown = ParagraphView::new(
        Arc::new(Document::parse(&format!(
            "[{caption}](https://example.org/)"
        ))),
        0,
        MarkdownImageHandle::default(),
        style,
        &queue.producer(),
        &mut |_, _| (),
    );

    #[track_caller]
    fn check<T>(
        widget: &mut impl Widget<T>,
        fonts: &FontContext,
        width: f32,
        position: Point,
        widths: [f32; 2],
    ) {
        let height = widget.measure(fonts, width).unwrap().height;
        widget
            .layout(fonts, Rect::from_xywh(4.0, 4.0, width, height))
            .unwrap();
        let idle = pixels(1.0, |canvas| widget.draw(canvas, fonts, false).unwrap());
        widget.handle_event(Event::PointerPosition { position });
        let hovered = pixels(1.0, |canvas| widget.draw(canvas, fonts, false).unwrap());
        const STRIDE: usize = LOGICAL_SIDE as usize * PIXEL_BYTES;
        let rows: Vec<_> = idle
            .as_chunks::<STRIDE>()
            .0
            .iter()
            .zip(hovered.as_chunks::<STRIDE>().0)
            .map(|(idle, hovered)| {
                idle.as_chunks::<PIXEL_BYTES>()
                    .0
                    .iter()
                    .zip(hovered.as_chunks::<PIXEL_BYTES>().0)
                    .filter(|(a, b)| a != b)
                    .count()
            })
            .filter(|width| *width > 0)
            .collect();
        assert_eq!(
            rows.len(),
            2,
            "expected an underline on each line, got {rows:?}"
        );
        for (actual, expected) in rows.into_iter().zip(widths) {
            assert!(
                (actual as f32 - expected).abs() <= 1.0,
                "underline covers {actual} pixels for {expected} pixels of text"
            );
        }
    }
    check(&mut standalone, &fonts, width, position, widths);
    check(&mut markdown, &fonts, width, position, widths);
}

#[test]
fn standalone_focus_and_hit_testing_follow_the_caption_when_the_row_resizes() {
    let fonts = FontContext::new(FontMgr::new());
    let style = Appearance::Dark.link_style();
    let prefix = "A long link title that wraps";
    let prefix_width = build_paragraph(
        &fonts,
        prefix,
        style.font_size,
        style.font_families,
        style.colors.text,
        f32::INFINITY,
        FontStyle::normal(),
    )
    .longest_line();
    let mut link = Link::with_style(
        Action {
            label: format!("{prefix} end"),
            address: "https://example.org/".into(),
            message: (),
        },
        style.clone(),
    );

    // Use the same control throughout. A column can give it the whole row,
    // first as one line and then with empty space beside its short final line.
    for (width, wraps) in [
        (290.0, false),
        (prefix_width + style.font_size, true),
        (290.0, false),
    ] {
        let height = link.measure(&fonts, width).unwrap().height;
        let rect = Rect::from_xywh(3.0, 4.0, width, height);
        link.layout(&fonts, rect).unwrap();
        link.focus_first();
        let mut builder = crate::AccessibilityBuilder::new("fixture", rect);
        let mut roots = Vec::new();
        link.append_accessibility(&mut builder, &mut vec![0], &mut roots);
        let (tree, _) = builder.finish(roots).into_parts();
        let runs: Vec<_> = tree
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == accesskit::Role::TextRun)
            .map(|(_, node)| node)
            .collect();
        assert_eq!(
            runs.iter()
                .filter_map(|run| run.value())
                .collect::<String>(),
            format!("{prefix} end")
        );
        assert_eq!(
            runs.iter()
                .filter_map(|run| run.bounds())
                .any(|r| r.y0 > runs[0].bounds().unwrap().y0),
            wraps
        );
        let target = link.focused_rect().unwrap();
        if !wraps {
            assert!(target.right < rect.right - style.font_size);
        }
        let inside = Point::new(target.left + 2.0, target.bottom - 2.0);
        let empty = Point::new(
            if wraps {
                target.right - 2.0
            } else {
                rect.right - 2.0
            },
            inside.y,
        );
        link.handle_event(Event::PointerPosition { position: inside });
        assert_eq!(link.cursor_icon(), CursorIcon::Pointer);
        link.handle_event(Event::PointerPosition { position: empty });
        assert_eq!(link.cursor_icon(), CursorIcon::Default);

        let focused = pixels(1.0, |canvas| link.draw(canvas, &fonts, false).unwrap());
        link.clear_focus();
        let idle = pixels(1.0, |canvas| link.draw(canvas, &fonts, false).unwrap());
        assert_ne!(focused, idle);
        // The right edge of a full-row outline would cross this rectangle.
        // Ignore the top half, which can legitimately contain the longer line.
        for y in (rect.center_y().ceil() as usize + 2)..rect.bottom.ceil() as usize {
            let start = (y * LOGICAL_SIDE as usize + empty.x as usize - 1) * PIXEL_BYTES;
            let end = (y * LOGICAL_SIDE as usize + rect.right.ceil() as usize) * PIXEL_BYTES;
            assert_eq!(&focused[start..end], &idle[start..end]);
        }
    }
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
                            reference_outline(canvas, &style.link, *rect);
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
