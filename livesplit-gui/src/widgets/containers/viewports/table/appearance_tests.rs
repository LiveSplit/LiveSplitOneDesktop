//! Captured scrollbar chrome and live viewport paint with retained scroll state.
//!
//! The panel owns geometry and input policy. CPU children only report their fixed
//! heights and record layout bounds; no native windows, globals or editor workflows
//! participate. Drawing must not change focus, offsets, pending work or drag state.

use crate::{
    appearance::theme::{Appearance, AppearanceHandle, LiveAppearance},
    graphics::{AlphaType, Color, ColorType, ImageInfo, surfaces, text::FontMgr},
    interaction::events::{MouseScrollDelta, ScrollSource, TouchPhase},
    widgets::{
        Insets, SCROLL_LINE_DISTANCE,
        containers::viewports::{scrollbar::Direction, table::*},
    },
};
use dpi::PhysicalPosition;
use std::{cell::Cell, rc::Rc};

// A fixed header and a small viewport expose both scrollbar axes with a
// long body; the short body also checks that neither lane paints without overflow.
const HEADER_HEIGHT: f32 = 32.0;
const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 160.0;

struct Content {
    height: f32,
    rect: Rc<Cell<Rect>>,
    focused: bool,
    fill: Color,
}

impl Widget<()> for Content {
    fn handle_event(&mut self, _event: Event<'_>) -> Update<()> {
        Update::none()
    }

    fn measure(&mut self, _fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: self.height,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect.set(rect);
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, _fonts: &FontContext, _: bool) -> GuiResult<()> {
        let mut paint = Paint::default();
        paint.set_color(self.fill);
        canvas.draw_rect(self.rect.get(), &paint);
        Ok(())
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.focused
            .then(|| Rect::from_xywh(self.rect.get().left, self.rect.get().top, 20.0, 20.0))
    }
}

#[track_caller]
fn assert_style<P>(panel: &TableViewport<(), P>, captured: Appearance) {
    let snapshot = |style: &PanelStyle| {
        (
            [
                style.background,
                style.fill,
                style.shadow,
                style.scrollbar_track,
                style.scrollbar_thumb,
                style.scrollbar_thumb_hover,
            ],
            [
                style.viewport_padding,
                style.content_padding.left,
                style.content_padding.top,
                style.content_padding.right,
                style.content_padding.bottom,
                style.border_radius,
                style.scrollbar_width,
                style.scrollbar_margin,
                style.scrollbar_radius,
                style.scrollbar_min_thumb_height,
            ],
            style.shadow_offset,
        )
    };

    assert_eq!(snapshot(&panel.style), snapshot(&fixture_style(captured)));
}

#[test]
fn viewport_keeps_captured_scrollbars_and_scroll_focus_drag_state_while_owner_paint_is_live() {
    let fonts = FontContext::new(FontMgr::new());

    for overflow in [false, true] {
        let mut owner = LiveAppearance::new(Appearance::Dark);
        let mut other = LiveAppearance::new(Appearance::Light);
        let header_rect = Rc::new(Cell::new(Rect::new_empty()));
        let body_rect = Rc::new(Cell::new(Rect::new_empty()));
        let build =
            |reader: AppearanceHandle, header_rect: Rc<Cell<Rect>>, body_rect: Rc<Cell<Rect>>| {
                TableViewport::new(
                    fixture_style(reader.get()),
                    if overflow { 600.0 } else { 100.0 },
                    Content {
                        height: HEADER_HEIGHT,
                        rect: header_rect.clone(),
                        focused: false,
                        fill: Color::TRANSPARENT,
                    },
                    Content {
                        height: if overflow { 900.0 } else { 30.0 },
                        rect: body_rect.clone(),
                        focused: true,
                        fill: Color::TRANSPARENT,
                    },
                    move || {
                        let appearance = reader.get();
                        TableViewportColors {
                            fill: appearance.dark_row_color(),
                            border: appearance.border_color(),
                        }
                    },
                )
            };

        let mut panel = build(owner.reader(), header_rect.clone(), body_rect.clone());
        let bounds = Rect::from_wh(WIDTH, HEIGHT);
        layout(&mut panel, &fonts, bounds);
        assert_eq!(panel.header_height, HEADER_HEIGHT);

        assert_eq!(
            panel.inner_rect,
            Rect::from_xywh(1.0, 1.0, WIDTH - 2.0, HEIGHT - 2.0)
        );

        assert_eq!(panel.scrollbar(Direction::Horizontal).is_some(), overflow);
        assert_eq!(panel.scrollbar(Direction::Vertical).is_some(), overflow);

        if overflow {
            panel.handle_event(Event::PointerPosition {
                position: panel.content_rect.center(),
            });
            let update = panel.handle_event(Event::MouseWheel {
                // One wheel line's distance as pixels, which scroll at once on
                // every platform; whole wheel notches may glide instead.
                delta: &MouseScrollDelta::PixelDelta(PhysicalPosition::new(
                    -f64::from(SCROLL_LINE_DISTANCE),
                    -f64::from(SCROLL_LINE_DISTANCE),
                )),
                phase: TouchPhase::Moved,
                source: ScrollSource::Unknown,
            });
            assert!(update.needs_redraw);
            assert!(update.message.is_none());
            // One wheel line's distance, within the overflow.
            assert_eq!(
                (panel.scroll_x.offset(), panel.scroll_y.offset()),
                (
                    SCROLL_LINE_DISTANCE.min(panel.scroll_x.max_offset()),
                    SCROLL_LINE_DISTANCE.min(panel.scroll_y.max_offset())
                )
            );
            layout(&mut panel, &fonts, bounds);
            // Retain an in-flight thumb gesture; draw must not consume it or
            // manufacture focus-scroll work when appearance changes.
            panel.thumb_drag = Some((Direction::Vertical, 4.0));
        }

        let state = (
            panel.scroll_x.offset(),
            panel.scroll_y.offset(),
            panel.thumb_drag,
            panel.pending_scroll_to_focus,
            panel.header_rect,
            panel.content_rect,
            header_rect.get(),
            body_rect.get(),
            panel.focused_rect(),
        );

        let dark = draw(&mut panel, &fonts);

        let mut independent = build(
            other.reader(),
            Rc::new(Cell::new(Rect::new_empty())),
            Rc::new(Cell::new(Rect::new_empty())),
        );

        layout(&mut independent, &fonts, bounds);
        let independent_pixels = draw(&mut independent, &fonts);

        for appearance in [
            Appearance::Dark,
            Appearance::Light,
            Appearance::Dark,
            Appearance::Light,
        ] {
            owner.set(appearance);
            let pixels = draw(&mut panel, &fonts);
            // Empty children expose all three live paint roles. Sample away
            // from rounded scrollbar ends and glyph antialiasing.
            assert_color(&pixels, (318, 158), appearance.dark_row_color());
            assert_color(&pixels, (20, 32), appearance.border_color());
            assert_color(&pixels, (0, 20), appearance.border_color());
            assert_style(&panel, Appearance::Dark);

            assert_eq!(
                (
                    panel.scroll_x.offset(),
                    panel.scroll_y.offset(),
                    panel.thumb_drag,
                    panel.pending_scroll_to_focus,
                    panel.header_rect,
                    panel.content_rect,
                    header_rect.get(),
                    body_rect.get(),
                    panel.focused_rect()
                ),
                state
            );

            assert!(panel.has_focus());
            // Painting requests nothing beyond the one frame an unbound native
            // scroll region asks for to reach its window's host (macOS only).
            assert_eq!(panel.frame_request(), panel.native.frame_request());

            if appearance == Appearance::Dark {
                assert_eq!(pixels, dark);
            }

            assert_eq!(draw(&mut independent, &fonts), independent_pixels);
        }

        let retained = draw(&mut panel, &fonts);
        drop(owner);
        other.set(Appearance::Dark);
        assert_eq!(draw(&mut panel, &fonts), retained);
        assert_style(&independent, Appearance::Light);

        assert_color(
            &draw(&mut independent, &fonts),
            (318, 158),
            Appearance::Dark.dark_row_color(),
        );
    }
}

#[test]
fn long_body_stops_painting_at_the_bottom_of_its_viewport() {
    let appearance = Appearance::Dark;
    let fonts = FontContext::new(FontMgr::new());
    let body_fill = Color::MAGENTA;

    for width in [WIDTH / 2.0, WIDTH * 2.0] {
        let mut panel = TableViewport::new(
            fixture_style(appearance),
            width,
            Content {
                height: HEADER_HEIGHT,
                rect: Rc::default(),
                focused: false,
                fill: Color::TRANSPARENT,
            },
            Content {
                height: HEIGHT * 3.0,
                rect: Rc::default(),
                focused: false,
                fill: body_fill,
            },
            || TableViewportColors {
                fill: appearance.dark_row_color(),
                border: appearance.border_color(),
            },
        );
        layout(&mut panel, &fonts, Rect::from_wh(WIDTH, HEIGHT));
        let x = panel.content_rect.left as usize + 2;
        let bottom = panel.content_rect.bottom as usize;
        let pixels = draw(&mut panel, &fonts);

        // The horizontal scrollbar has its own lane below the body, its
        // margin clear of the last row instead of covering its bottom.
        if let Some(track) = panel
            .scrollbar(Direction::Horizontal)
            .map(|bar| bar.track_rect)
        {
            assert_eq!(
                track.top,
                panel.content_rect.bottom + panel.style.scrollbar_margin
            );
        }

        assert_color(&pixels, (x, bottom - 1), body_fill);
        assert_color(&pixels, (x, HEIGHT as usize + 2), Color::TRANSPARENT);
        let offset = (bottom + 2) * ROW_BYTES + x * PIXEL_BYTES;
        assert_ne!(
            &pixels[offset..offset + PIXEL_BYTES],
            &[body_fill.r(), body_fill.g(), body_fill.b(), body_fill.a()],
        );
    }
}

#[test]
fn rows_reach_the_border_under_a_floating_vertical_scrollbar() {
    // The body used to stop a scrollbar width short of the border, leaving a
    // strip of table fill beside every row, scrollbar or not.
    let appearance = Appearance::Dark;
    let fonts = FontContext::new(FontMgr::new());
    let body_fill = Color::MAGENTA;
    let style = fixture_style(appearance);

    for body_height in [HEIGHT / 4.0, HEIGHT * 3.0] {
        let body_rect = Rc::new(Cell::new(Rect::new_empty()));
        let header_rect = Rc::new(Cell::new(Rect::new_empty()));
        let mut panel = TableViewport::new(
            style.clone(),
            WIDTH / 2.0,
            Content {
                height: HEADER_HEIGHT,
                rect: header_rect.clone(),
                focused: false,
                fill: Color::TRANSPARENT,
            },
            Content {
                height: body_height,
                rect: body_rect.clone(),
                focused: false,
                fill: body_fill,
            },
            || TableViewportColors {
                fill: Color::TRANSPARENT,
                border: Color::TRANSPARENT,
            },
        );
        layout(&mut panel, &fonts, Rect::from_wh(WIDTH, HEIGHT));

        // Both children span the inner width, whether the body overflows
        // vertically or not, so the scrollbar cannot change their width.
        assert_eq!(header_rect.get().right, panel.inner_rect.right);
        assert_eq!(body_rect.get().right, panel.inner_rect.right);
        assert_eq!(panel.content_rect.right, panel.inner_rect.right);
        assert_eq!(
            panel
                .scrollbar(Direction::Horizontal)
                .map(|bar| bar.track_rect),
            None
        );

        // The row paints right up to the border, beside the scrollbar's lane.
        let pixels = draw(&mut panel, &fonts);
        let y = panel.content_rect.top as usize + 2;
        let border_x = panel.inner_rect.right as usize - 1;
        assert_color(&pixels, (border_x, y), body_fill);

        // A vertical scrollbar floats over the rows, its margin inside the
        // border, as before.
        let track = panel
            .scrollbar(Direction::Vertical)
            .map(|bar| bar.track_rect);
        assert_eq!(track.is_some(), body_height > HEIGHT);

        if let Some(track) = track {
            assert_eq!(track.right, panel.inner_rect.right - style.scrollbar_margin);
            let thumb = panel
                .scrollbar(Direction::Vertical)
                .map(|bar| bar.painted_thumb())
                .expect("an overflowing body has a thumb");
            let center = thumb.center();
            assert_color(
                &pixels,
                (center.x as usize, center.y as usize),
                style.scrollbar_thumb,
            );
        }
    }
}

/// Content that paints past its own bounds on every side, as an outline or a
/// careless child might, to expose how far its parent lets it draw.
struct Spill {
    height: f32,
    overflow: f32,
    fill: Color,
    rect: Rect,
}

impl Widget<()> for Spill {
    fn handle_event(&mut self, _event: Event<'_>) -> Update<()> {
        Update::none()
    }

    fn measure(&mut self, _fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: self.height,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn draw(&mut self, canvas: &Canvas, _fonts: &FontContext, _: bool) -> GuiResult<()> {
        let mut paint = Paint::default();
        paint.set_color(self.fill);
        canvas.draw_rect(
            self.rect.with_outset((self.overflow, self.overflow)),
            &paint,
        );
        Ok(())
    }
}

#[test]
fn header_and_body_paint_stays_inside_the_table() {
    // Logical points. The spill exceeds the header's vertical clip bleed, so
    // any clip reaching past the table would let paint reach the sampled
    // pixels beside it.
    const SPILL: f32 = 30.0;
    const INSET: f32 = 20.0;
    let appearance = Appearance::Dark;
    let fonts = FontContext::new(FontMgr::new());
    let (header_fill, body_fill) = (Color::CYAN, Color::MAGENTA);

    let mut panel = TableViewport::new(
        fixture_style(appearance),
        WIDTH * 2.0,
        Spill {
            height: HEADER_HEIGHT,
            overflow: SPILL,
            fill: header_fill,
            rect: Rect::default(),
        },
        Spill {
            height: HEIGHT * 3.0,
            overflow: SPILL,
            fill: body_fill,
            rect: Rect::default(),
        },
        || TableViewportColors {
            fill: Color::TRANSPARENT,
            border: Color::TRANSPARENT,
        },
    );
    let bounds = Rect::from_xywh(INSET, INSET, WIDTH, HEIGHT);
    layout(&mut panel, &fonts, bounds);
    let pixels = draw(&mut panel, &fonts);

    let left = bounds.left as usize + 2;
    let right = bounds.right as usize + 2;
    let header_y = panel.header_rect.center_y() as usize;
    let body_y = panel.content_rect.center_y() as usize;

    // The table still shows its own header and body.
    assert_color(&pixels, (left, header_y), header_fill);
    assert_color(&pixels, (left, body_y), body_fill);

    // Neither reaches above the table (the header's bleed began one point
    // above it) or past its right edge.
    assert_color(&pixels, (left, bounds.top as usize - 1), Color::TRANSPARENT);
    assert_color(&pixels, (right, header_y), Color::TRANSPARENT);
    assert_color(&pixels, (right, body_y), Color::TRANSPARENT);
}

// Bounded RGBA fixture dimensions retain the earlier table-paint sample positions.
const RASTER_WIDTH: i32 = 1000;
const RASTER_HEIGHT: i32 = 200;
const PIXEL_BYTES: usize = 4;
const ROW_BYTES: usize = RASTER_WIDTH as usize * PIXEL_BYTES;

fn fixture_style(appearance: Appearance) -> PanelStyle {
    let mut style = appearance.panel_style();
    style.viewport_padding = 0.0;
    style.content_padding = Insets::default();
    style.scrollbar_margin = 6.0;
    style.shadow = Color::TRANSPARENT;
    style.border_radius = 0.0;
    style
}

#[track_caller]
fn layout(widget: &mut impl Widget<()>, fonts: &FontContext, bounds: Rect) {
    widget
        .layout(fonts, bounds)
        .expect("the table fixture lays out without a window");
}

#[track_caller]
fn draw(widget: &mut impl Widget<()>, fonts: &FontContext) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((RASTER_WIDTH, RASTER_HEIGHT))
        .expect("the bounded table CPU surface allocates");
    let canvas = surface.canvas();
    canvas.clear(Color::TRANSPARENT);
    widget
        .draw(canvas, fonts, false)
        .expect("the retained table widget draws on CPU");
    let mut pixels = vec![0; ROW_BYTES * RASTER_HEIGHT as usize];
    assert!(canvas.read_pixels(
        &ImageInfo::new(
            (RASTER_WIDTH, RASTER_HEIGHT),
            ColorType::RGBA8888,
            AlphaType::Premul
        ),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

#[track_caller]
fn assert_color(pixels: &[u8], point: (usize, usize), color: Color) {
    let offset = (point.1 * RASTER_WIDTH as usize + point.0) * PIXEL_BYTES;

    assert_eq!(
        &pixels[offset..offset + PIXEL_BYTES],
        &[color.r(), color.g(), color.b(), color.a()]
    );
}

#[test]
fn only_the_hovered_table_axis_highlights() {
    let fonts = FontContext::new(FontMgr::new());
    let style = fixture_style(Appearance::Light);
    let child = |height| Content {
        height,
        rect: Rc::new(Cell::new(Rect::new_empty())),
        focused: false,
        fill: Color::TRANSPARENT,
    };
    let mut table = TableViewport::new(
        style.clone(),
        WIDTH * 2.0,
        child(HEADER_HEIGHT),
        child(HEIGHT * 2.0),
        || TableViewportColors {
            fill: Color::WHITE,
            border: Color::BLACK,
        },
    );
    layout(&mut table, &fonts, Rect::from_wh(WIDTH, HEIGHT));
    let axes = [Direction::Horizontal, Direction::Vertical];
    for axis in axes {
        let bar = table.scrollbar(axis).unwrap();
        let track = bar.track_rect;
        let empty_track = match axis {
            Direction::Vertical => Point::new(track.center_x(), track.bottom - 1.0),
            Direction::Horizontal => Point::new(track.right - 1.0, track.center_y()),
        };
        table.handle_event(Event::PointerPosition {
            position: empty_track,
        });
        assert!(table.highlighted_bar().is_none());
        let position = bar.painted_thumb().center();
        assert!(
            table
                .handle_event(Event::PointerPosition { position })
                .needs_redraw
        );
        assert!(
            !table
                .handle_event(Event::PointerPosition { position })
                .needs_redraw
        );
        let pixels = draw(&mut table, &fonts);
        for painted_axis in axes {
            let center = table
                .scrollbar(painted_axis)
                .unwrap()
                .painted_thumb()
                .center();
            assert_color(
                &pixels,
                (center.x as usize, center.y as usize),
                if painted_axis == axis {
                    style.scrollbar_thumb_hover
                } else {
                    style.scrollbar_thumb
                },
            );
        }
    }
    assert!(table.handle_event(Event::CursorLeft).needs_redraw);
    assert!(table.highlighted_bar().is_none());
}
