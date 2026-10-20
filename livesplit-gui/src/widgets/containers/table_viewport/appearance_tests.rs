//! Captured scrollbar chrome and live viewport paint with retained scroll state.
//!
//! The panel owns geometry and input policy. CPU children only report their fixed
//! heights and record layout bounds; no native windows, globals or editor workflows
//! participate. Drawing must not change focus, offsets, pending work or drag state.

use crate::{
    FrameRequest,
    skia_safe::{AlphaType, Color, ColorType, FontMgr, ImageInfo, surfaces},
    theme::{Appearance, AppearanceHandle, LiveAppearance},
    widgets::{Insets, containers::table_viewport::*},
};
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
}

impl Widget<()> for Content {
    fn handle_event(&mut self, _event: WidgetEvent<'_>) -> WidgetUpdate<()> {
        WidgetUpdate::none()
    }

    fn measure(&mut self, _fonts: &FontContext, width: f32) -> GuiResult<WidgetMeasure> {
        Ok(WidgetMeasure {
            width,
            height: self.height,
        })
    }

    fn layout(&mut self, _fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect.set(rect);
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

fn assert_style<P>(panel: &TableViewport<(), P>, captured: Appearance) {
    let original = captured.panel_style();
    assert_eq!(
        [
            panel.style.background,
            panel.style.fill,
            panel.style.scrollbar_track,
            panel.style.scrollbar_thumb
        ],
        [
            original.background,
            original.fill,
            original.scrollbar_track,
            original.scrollbar_thumb
        ]
    );
    assert_eq!(panel.style.shadow, Color::TRANSPARENT);
    assert_eq!(
        [
            panel.style.viewport_padding,
            panel.style.scrollbar_gutter,
            panel.style.scrollbar_margin,
            panel.style.border_radius
        ],
        [0.0, 0.0, 6.0, 0.0]
    );
    assert_eq!(
        [
            panel.style.content_padding.left,
            panel.style.content_padding.top,
            panel.style.content_padding.right,
            panel.style.content_padding.bottom
        ],
        [0.0; 4]
    );
    assert_eq!(
        [
            panel.style.scrollbar_width,
            panel.style.scrollbar_radius,
            panel.style.scrollbar_min_thumb_height
        ],
        [
            original.scrollbar_width,
            original.scrollbar_radius,
            original.scrollbar_min_thumb_height
        ]
    );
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
                    },
                    Content {
                        height: if overflow { 900.0 } else { 30.0 },
                        rect: body_rect.clone(),
                        focused: true,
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
        assert_eq!(panel.horizontal_scrollbar_track_rect().is_some(), overflow);
        assert_eq!(panel.vertical_scrollbar_track_rect().is_some(), overflow);

        if overflow {
            panel.handle_event(WidgetEvent::PointerPosition {
                position: panel.content_rect.center(),
            });
            let update = panel.handle_event(WidgetEvent::MouseWheel(&MouseScrollDelta::LineDelta(
                -1.0, -1.0,
            )));
            assert!(update.needs_redraw);
            assert!(update.message.is_none());
            assert_eq!((panel.scroll_offset_x, panel.scroll_offset_y), (56.0, 56.0));
            layout(&mut panel, &fonts, bounds);
            // Retain an in-flight thumb gesture; draw must not consume it or
            // manufacture focus-scroll work when appearance changes.
            panel.thumb_drag_offset_x = Some(3.0);
            panel.thumb_drag_offset_y = Some(4.0);
        }

        let state = (
            panel.scroll_offset_x,
            panel.scroll_offset_y,
            panel.thumb_drag_offset_x,
            panel.thumb_drag_offset_y,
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
                    panel.scroll_offset_x,
                    panel.scroll_offset_y,
                    panel.thumb_drag_offset_x,
                    panel.thumb_drag_offset_y,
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
            assert_eq!(panel.frame_request(), FrameRequest::default());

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

// Bounded RGBA fixture dimensions retain the earlier table-paint sample positions.
const RASTER_WIDTH: i32 = 1000;
const RASTER_HEIGHT: i32 = 200;
const PIXEL_BYTES: usize = 4;
const ROW_BYTES: usize = RASTER_WIDTH as usize * PIXEL_BYTES;

fn fixture_style(appearance: Appearance) -> PanelStyle {
    let mut style = appearance.panel_style();
    style.viewport_padding = 0.0;
    style.content_padding = Insets::default();
    style.scrollbar_gutter = 0.0;
    style.scrollbar_margin = 6.0;
    style.shadow = Color::TRANSPARENT;
    style.border_radius = 0.0;
    style
}

fn layout(widget: &mut impl Widget<()>, fonts: &FontContext, bounds: Rect) {
    widget
        .layout(fonts, bounds)
        .expect("the table fixture lays out without a window");
}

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
            AlphaType::Premul,
            None
        ),
        &mut pixels,
        ROW_BYTES,
        (0, 0),
    ));
    pixels
}

fn assert_color(pixels: &[u8], point: (usize, usize), color: Color) {
    let offset = (point.1 * RASTER_WIDTH as usize + point.0) * PIXEL_BYTES;
    assert_eq!(
        &pixels[offset..offset + PIXEL_BYTES],
        &[color.r(), color.g(), color.b(), color.a()]
    );
}
