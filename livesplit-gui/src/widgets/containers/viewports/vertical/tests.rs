//! Fixed-width overflow chrome, child clipping and ordinary inset behavior.
//!
//! CPU probes own their size and placement. No native surface, event loop or
//! application state participates; external chrome must stay in caller-owned space.

use crate::{
    appearance::theme::Appearance,
    graphics::{AlphaType, Color, ColorType, ImageInfo, Paint, surfaces, text::FontMgr},
    widgets::{Insets, containers::viewports::vertical::*},
};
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
    fn handle_event(&mut self, _: Event<'_>) -> Update<()> {
        Update::none()
    }

    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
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

fn fixture<const PANEL: bool>() -> (VerticalViewport<(), PANEL>, Rc<Cell<f32>>, Rc<Cell<Rect>>) {
    let height = Rc::new(Cell::new(SHORT));
    let placed = Rc::new(Cell::new(Rect::new_empty()));
    let mut style = Appearance::Dark.panel_style();
    style.viewport_padding = 0.0;
    style.content_padding = Insets::default();
    style.scrollbar_margin = 0.0;
    style.scrollbar_track = Color::BLUE;
    style.scrollbar_thumb = Color::GREEN;
    (
        VerticalViewport::new(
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

#[cfg(native_scroll_regions)]
#[test]
fn a_native_track_uses_trailing_space_before_narrowing_the_child() {
    use crate::host::scroll::{Frame, NativeScrollbars, Region, RegionHost};

    #[derive(Clone, Copy)]
    struct Host(NativeScrollbars);

    impl RegionHost for Host {
        fn register(&self, _: usize) -> GuiResult<Option<Box<dyn Region>>> {
            Ok(Some(Box::new(*self)))
        }
    }

    impl Region for Host {
        fn scrollbars(&self) -> NativeScrollbars {
            self.0
        }

        fn configure(&self, _: Rect, _: Rect, _: (f32, f32)) {}

        fn set_clip(&self, _: Rect) {}

        fn offset(&self) -> Point {
            Point::default()
        }

        fn move_to(&self, _: Point) {}
    }

    let fonts = FontContext::new(FontMgr::new());
    for bar_width in [0.0, GAP] {
        let (mut viewport, height, placed) = fixture::<false>();
        let padding = GAP / 2.0;
        viewport.style.content_padding.right = padding;
        viewport
            .scroll
            .bind_native(Frame::new(&Host(NativeScrollbars {
                width: bar_width,
                height: bar_width,
            })));
        for child_height in [SHORT, TALL, SHORT] {
            height.set(child_height);
            viewport.layout(&fonts, bounds()).unwrap();
            let trailing = if child_height > VIEW_HEIGHT {
                padding.max(bar_width)
            } else {
                padding
            };
            assert_eq!(placed.get().right, bounds().right - trailing);
            assert!(viewport.layout.as_ref().unwrap().scrollbar.is_none());
        }
    }
}

#[test]
fn dialog_content_ends_at_the_footer_when_it_fits_or_scrolls_to_the_end() {
    let fonts = FontContext::new(FontMgr::new());
    for appearance in [Appearance::Light, Appearance::Dark] {
        let (mut viewport, height, placed) = fixture::<true>();
        viewport.style = appearance.dialog_scroll_style();
        let footer_gap = appearance.dialog_footer_style().padding.top;
        // One case fits exactly below the top inset. The other reaches the
        // same footer only after scrolling through several more rows.
        for content_height in [VIEW_HEIGHT - viewport.style.content_padding.top, TALL] {
            height.set(content_height);
            viewport.layout(&fonts, bounds()).unwrap();
            viewport
                .scroll
                .set_scroll_offset(viewport.scroll.max_scroll_offset());
            viewport.layout(&fonts, bounds()).unwrap();
            let buttons_top = bounds().bottom + footer_gap;
            assert_eq!(buttons_top - placed.get().bottom, 16.0);
        }
    }
}

#[test]
fn external_overflow_never_changes_width_and_chrome_hits_only_the_gap() {
    let fonts = FontContext::new(FontMgr::new());
    let (viewport, height, placed) = fixture::<false>();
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
            layout.scrollbar.map(|bar| bar.track_rect).is_some(),
            child_height > VIEW_HEIGHT
        );

        let center = Point::new(bounds().right + GAP * 0.5, bounds().center_y());

        assert_eq!(
            viewport.contains_cursor_position(center),
            child_height > VIEW_HEIGHT
        );

        if let Some(track) = layout.scrollbar.map(|bar| bar.track_rect) {
            assert!(track.left >= bounds().right && track.right <= bounds().right + GAP);
            assert!(layout.scrollbar_track_contains(center));
            assert!(!layout.scrollbar_track_contains(Point::new(bounds().right - 0.5, center.y)));
            assert!(!layout.scrollbar_track_contains(Point::new(bounds().right + GAP, center.y)));
        }
    }
}

#[test]
fn trailing_padding_hosts_the_track_without_moving_the_child_or_intercepting_its_edge() {
    let fonts = FontContext::new(FontMgr::new());
    #[track_caller]
    fn check<const PANEL: bool>(fonts: &FontContext) {
        let (mut viewport, height, placed) = fixture::<PANEL>();
        let width = viewport.style.scrollbar_width;
        for padding in [0.0, width * 0.5, width, width * 2.0] {
            viewport.style.content_padding.right = padding;
            let expected = WIDTH - padding.max(width);
            for child_height in [SHORT, VIEW_HEIGHT, VIEW_HEIGHT + 1.0, SHORT] {
                height.set(child_height);
                viewport.layout(fonts, bounds()).unwrap();
                assert_eq!(placed.get().width(), expected);
                let layout = viewport.layout.unwrap();
                assert_eq!(layout.scrollbar.is_some(), child_height > VIEW_HEIGHT);
                if let Some(bar) = layout.scrollbar {
                    let track = bar.track_rect;
                    assert!(track.left >= placed.get().right && track.right <= bounds().right);
                    assert!(layout.scrollbar_track_contains(track.center()));
                    assert!(!layout.scrollbar_track_contains(Point::new(
                        placed.get().right - 0.5,
                        track.center_y()
                    )));
                }
            }
        }
    }
    check::<true>(&fonts);
    check::<false>(&fonts);
}

#[test]
fn overlay_uses_child_padding_without_narrowing_rows_or_intercepting_controls() {
    let fonts = FontContext::new(FontMgr::new());
    let (viewport, height, placed) = fixture::<false>();
    let mut viewport = viewport.with_scrollbar_over_child_padding(GAP);

    for extent in [SHORT, VIEW_HEIGHT + 1.0, TALL, SHORT] {
        height.set(extent);
        viewport.layout(&fonts, bounds()).unwrap();
        assert_eq!(placed.get().left, bounds().left);
        assert_eq!(placed.get().right, bounds().right);
        let layout = viewport.layout.unwrap();
        let lane_left = bounds().right - GAP;
        let center = Point::new(lane_left + 0.5 * GAP, bounds().center_y());
        assert_eq!(
            layout.scrollbar_track_contains(center),
            extent > VIEW_HEIGHT
        );
        assert!(!layout.scrollbar_track_contains(Point::new(lane_left - 0.5, center.y)));
        if let Some(bar) = layout.scrollbar {
            assert_eq!(bar.track_rect.center_x(), center.x);
            assert!(bar.track_rect.left >= lane_left);
            assert!(bar.track_rect.right <= bounds().right);
        }
    }
}

#[test]
fn external_chrome_paints_in_the_gap_after_clipping_the_child() {
    let fonts = FontContext::new(FontMgr::new());
    let (viewport, height, _) = fixture::<false>();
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
            &ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul),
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

#[test]
fn crossing_the_overflow_threshold_measures_wrapped_content_once_at_the_same_width() {
    struct Wrapped(Rc<Cell<usize>>);
    impl Widget<()> for Wrapped {
        fn handle_event(&mut self, _: Event<'_>) -> Update<()> {
            Update::none()
        }

        fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
            // A second, narrower measurement would wrap onto another line.
            self.0.set(self.0.get() + 1);
            Ok(Measure {
                width,
                height: if width >= WIDTH { SHORT } else { SHORT * 2.0 },
            })
        }

        fn layout(&mut self, _: &FontContext, _: Rect) -> GuiResult<()> {
            Ok(())
        }

        fn draw(&mut self, _: &Canvas, _: &FontContext, _: bool) -> GuiResult<()> {
            Ok(())
        }
    }

    #[track_caller]
    fn check<const PANEL: bool>(fonts: &FontContext) {
        let style = fixture::<PANEL>().0.style;
        let outer_width = WIDTH + style.scrollbar_width;
        let calls = Rc::new(Cell::new(0));
        let mut viewport = VerticalViewport::<(), PANEL>::new(style, Wrapped(calls.clone()));
        assert_eq!(viewport.measure(fonts, outer_width).unwrap().height, SHORT);
        for height in [SHORT, SHORT - 1.0, VIEW_HEIGHT] {
            calls.set(0);
            viewport
                .layout(fonts, Rect::from_wh(outer_width, height))
                .unwrap();
            let layout = viewport.layout.unwrap();
            let overflows = height < SHORT;
            assert_eq!(layout.scrollbar.is_some(), overflows);
            assert_eq!(calls.get(), 1);
            assert_eq!(layout.content_rect().width(), WIDTH);
            assert_eq!(layout.max_scroll_offset(), (SHORT - height).max(0.0));
        }
    }
    let fonts = FontContext::new(FontMgr::new());
    check::<true>(&fonts);
    check::<false>(&fonts);
}

#[test]
fn only_the_visible_thumb_highlights_and_a_grab_keeps_it_highlighted_outside() {
    #[track_caller]
    fn check<const PANEL: bool>(fonts: &FontContext) {
        let (mut viewport, height, _) = fixture::<PANEL>();
        height.set(TALL);
        viewport.layout(fonts, bounds()).unwrap();
        let bar = viewport.layout.unwrap().scrollbar.unwrap();
        let thumb = bar.painted_thumb().center();
        let track_end = Point::new(thumb.x, bar.track_rect.bottom - 1.0);
        let mut surface = surfaces::raster_n32_premul((256, 128)).unwrap();
        let sample = |viewport: &mut VerticalViewport<(), PANEL>, canvas: &Canvas| {
            viewport.draw(canvas, fonts, false).unwrap();
            let mut rgba = [0; 4];
            assert!(canvas.read_pixels(
                &ImageInfo::new((1, 1), ColorType::RGBA8888, AlphaType::Premul),
                &mut rgba,
                4,
                (thumb.x as i32, thumb.y as i32)
            ));
            rgba
        };
        let resting = sample(&mut viewport, surface.canvas());
        viewport.handle_event(Event::PointerPosition {
            position: track_end,
        });
        assert_eq!(sample(&mut viewport, surface.canvas()), resting);
        let hover = Event::PointerPosition { position: thumb };
        assert!(viewport.handle_event(hover.clone()).needs_redraw);
        let highlighted = sample(&mut viewport, surface.canvas());
        assert_ne!(resting, highlighted);
        assert!(!viewport.handle_event(hover).needs_redraw);
        assert!(viewport.handle_event(Event::CursorLeft).needs_redraw);
        assert_eq!(sample(&mut viewport, surface.canvas()), resting);

        viewport.handle_event(Event::PointerPosition { position: thumb });
        assert!(viewport.scroll.handle_mouse_input(
            viewport.layout.as_ref(),
            ElementState::Pressed,
            MouseButton::Left
        ));
        assert!(viewport.captures_pointer());
        viewport.handle_event(Event::CursorLeft);
        assert_eq!(sample(&mut viewport, surface.canvas()), highlighted);
        assert!(
            viewport
                .handle_event(Event::WindowFocused(false))
                .needs_redraw
        );
        assert!(!viewport.captures_pointer());
        assert_eq!(sample(&mut viewport, surface.canvas()), resting);
    }
    let fonts = FontContext::new(FontMgr::new());
    check::<false>(&fonts);
    check::<true>(&fonts);
}

#[test]
fn restoring_a_bookmark_overrides_focus_reveal_and_clamps_to_the_new_content() {
    let fonts = FontContext::new(FontMgr::new());
    let (viewport, height, _) = fixture::<true>();
    let position = ScrollPosition::default();
    let mut viewport = viewport.with_position(position.clone());
    height.set(TALL);
    viewport.layout(&fonts, bounds()).unwrap();

    viewport.request_scroll_to_focus();
    position.restore(TALL);
    viewport.layout(&fonts, bounds()).unwrap();
    assert_eq!(position.offset(), TALL - VIEW_HEIGHT);
    assert!(!viewport.pending_scroll_to_focus);

    position.restore(position.offset());
    height.set(SHORT);
    viewport.layout(&fonts, bounds()).unwrap();
    assert_eq!(position.offset(), 0.0);
}
