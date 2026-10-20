//! Fixed-width overflow chrome, child clipping and ordinary inset behavior.
//!
//! CPU probes own their size and placement. No native surface, event loop or
//! application state participates; external chrome must stay in caller-owned space.

use crate::{
    theme::Appearance,
    widgets::{Insets, containers::scroll_viewport::*},
};
use skia_safe::{AlphaType, Color, ColorType, FontMgr, ImageInfo, Paint, surfaces};
use std::{cell::Cell, rc::Rc};

// Logical pixels. A nonzero origin exposes accidentally content-relative chrome;
// the gap is wider than the track and the two heights straddle overflow.
const WIDTH: f32 = 180.0;
const GAP: f32 = 16.0;
const SHORT: f32 = 20.0;
const TALL: f32 = 100.0;
const VIEW_HEIGHT: f32 = 60.0;

struct Content {
    height: Rc<Cell<f32>>,
    placed: Rc<Cell<Rect>>,
}

impl Widget<()> for Content {
    fn handle_event(&mut self, _: WidgetEvent<'_>) -> WidgetUpdate<()> {
        WidgetUpdate::none()
    }

    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<WidgetMeasure> {
        Ok(WidgetMeasure {
            width,
            height: self.height.get(),
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.placed.set(rect);
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, _: &FontContext, _: bool) -> GuiResult<()> {
        // Intentionally paint past the child: the viewport must enforce its clip
        // before drawing external chrome, independently of the child's behavior.
        let mut paint = Paint::default();
        paint.set_color(Color::RED);
        canvas.draw_paint(&paint);
        Ok(())
    }
}

fn fixture() -> (ScrollViewport<()>, Rc<Cell<f32>>, Rc<Cell<Rect>>) {
    let height = Rc::new(Cell::new(SHORT));
    let placed = Rc::new(Cell::new(Rect::new_empty()));
    let mut style = Appearance::Dark.panel_style();
    style.viewport_padding = 0.0;
    style.content_padding = Insets::default();
    style.scrollbar_margin = 0.0;
    style.scrollbar_gutter = 4.0;
    style.scrollbar_track = Color::BLUE;
    style.scrollbar_thumb = Color::GREEN;
    (
        ScrollViewport::new(
            style,
            Content {
                height: height.clone(),
                placed: placed.clone(),
            },
        ),
        height,
        placed,
    )
}

fn bounds() -> Rect {
    Rect::from_xywh(7.0, 11.0, WIDTH, VIEW_HEIGHT)
}

#[test]
fn external_overflow_never_changes_width_and_chrome_hits_only_the_gap() {
    let fonts = FontContext::new(FontMgr::new());
    let (viewport, height, placed) = fixture();
    let mut viewport = viewport.fixed_width_with_external_scrollbar(WIDTH, GAP);

    for child_height in [SHORT, TALL, SHORT, TALL] {
        height.set(child_height);

        for available in [WIDTH * 0.5, WIDTH * 2.0] {
            assert_eq!(viewport.measure(&fonts, available).unwrap().width, WIDTH);
        }

        viewport.layout(&fonts, bounds()).unwrap();
        assert_eq!(placed.get().width(), WIDTH);
        let layout = viewport.layout.as_ref().unwrap();
        assert_eq!(
            layout.scrollbar_track_rect.is_some(),
            child_height > VIEW_HEIGHT
        );
        let center = Point::new(bounds().right + GAP * 0.5, bounds().center_y());
        assert_eq!(
            viewport.contains_cursor_position(center),
            child_height > VIEW_HEIGHT
        );

        if let Some(track) = layout.scrollbar_track_rect {
            assert!(track.left >= bounds().right && track.right <= bounds().right + GAP);
            assert!(layout.scrollbar_track_contains(center));
            assert!(!layout.scrollbar_track_contains(Point::new(bounds().right - 0.5, center.y)));
            assert!(!layout.scrollbar_track_contains(Point::new(bounds().right + GAP, center.y)));
        }
    }
}

#[test]
fn default_viewport_still_reflows_into_its_own_scrollbar_lane() {
    let fonts = FontContext::new(FontMgr::new());
    let (mut viewport, height, placed) = fixture();
    assert_eq!(viewport.measure(&fonts, WIDTH).unwrap().width, WIDTH);
    viewport.layout(&fonts, bounds()).unwrap();
    assert_eq!(placed.get().width(), WIDTH);
    height.set(TALL);
    viewport.layout(&fonts, bounds()).unwrap();
    assert_eq!(
        placed.get().width(),
        WIDTH - viewport.style.scrollbar_width - viewport.style.scrollbar_gutter
    );
    let track = viewport
        .layout
        .as_ref()
        .unwrap()
        .scrollbar_track_rect
        .unwrap();
    assert!(track.left >= bounds().left && track.right <= bounds().right);
    assert!(
        !viewport
            .contains_cursor_position(Point::new(bounds().right + GAP * 0.5, bounds().center_y()))
    );
}

#[test]
fn external_chrome_paints_in_the_gap_after_clipping_the_child() {
    let fonts = FontContext::new(FontMgr::new());
    let (viewport, height, _) = fixture();
    height.set(TALL);
    let mut viewport = viewport.fixed_width_with_external_scrollbar(WIDTH, GAP);
    viewport.layout(&fonts, bounds()).unwrap();
    // Bounded surface encloses the content, gap and an untouched neighbor pixel.
    let mut surface = surfaces::raster_n32_premul((256, 128)).unwrap();
    let canvas = surface.canvas();
    canvas.clear(Color::TRANSPARENT);
    viewport.draw(canvas, &fonts, false).unwrap();
    let pixel = |x, y| {
        let mut rgba = [0; 4];
        assert!(canvas.read_pixels(
            &ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul, None),
            &mut rgba,
            4,
            (x, y)
        ));
        rgba
    };

    assert_eq!(pixel(180, 15), [255, 0, 0, 255]);
    assert_eq!(pixel(195, 15), [0, 255, 0, 255]);
    assert_eq!(pixel(204, 15), [0, 0, 0, 0]);
    assert_eq!(pixel(180, 10), [0, 0, 0, 0]);
}
