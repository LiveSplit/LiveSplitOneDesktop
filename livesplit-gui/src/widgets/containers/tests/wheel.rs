//! Wheel targeting through real scroll wrappers and collection dispatch.
//!
//! CPU children expose their placed bounds, so tests observe actual scrolling
//! without native windows or private offset access. The owner supplies logical
//! positions and complete phase streams; lifecycle loss must release all areas,
//! including those without keyboard focus.

use crate::{
    FontContext, GuiResult,
    appearance::theme::Appearance,
    graphics::{Point, Rect, text::FontMgr},
    interaction::events::{MouseScrollDelta, ScrollSource, TouchPhase},
    widgets::{
        Event, Insets, Measure, Update, Widget,
        containers::{
            Column, Row, ScrollPanel, ScrollViewport, TableViewport, TableViewportColors,
        },
    },
};
use dpi::PhysicalPosition;
use std::{cell::Cell, rc::Rc};

// Logical pixels. Two 100-pixel bodies overflow their 60-pixel viewports;
// six-pixel deltas stay away from both ends throughout the targeting checks.
const WIDTH: f32 = 180.0;
const HEIGHT: f32 = 60.0;
const CONTENT_HEIGHT: f32 = 100.0;
const STEP: f64 = -6.0;

struct Content {
    placed: Rc<Cell<Rect>>,
    height: f32,
}

impl Widget<()> for Content {
    fn handle_event(&mut self, _: Event<'_>) -> Update<()> {
        Update::none()
    }

    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: self.height,
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.placed.set(rect);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Viewport,
    Panel,
    Table,
}

struct Area(Box<dyn Widget<()>>);

impl Widget<()> for Area {
    fn handle_event(&mut self, event: Event<'_>) -> Update<()> {
        self.0.handle_event(event)
    }

    fn measure(&mut self, fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        let mut measure = self.0.measure(fonts, width)?;
        // The owner constrains the viewport, independently of its child's
        // intrinsic height; otherwise a row legitimately fits the entire body.
        measure.height = HEIGHT;
        Ok(measure)
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.0.layout(fonts, rect)
    }
}

fn area(kind: Kind) -> (Area, Rc<Cell<Rect>>) {
    let placed = Rc::new(Cell::new(Rect::new_empty()));

    let content = Content {
        placed: placed.clone(),
        height: CONTENT_HEIGHT,
    };

    (wrap(kind, content), placed)
}

fn wrap(kind: Kind, content: impl Widget<()> + 'static) -> Area {
    let mut style = Appearance::Dark.panel_style();
    style.viewport_padding = 0.0;
    style.content_padding = Insets::default();

    let widget: Box<dyn Widget<()>> = match kind {
        Kind::Viewport => Box::new(ScrollViewport::new(style, content)),
        Kind::Panel => Box::new(ScrollPanel::new(style, content)),
        Kind::Table => Box::new(TableViewport::new(
            style,
            WIDTH,
            Content {
                placed: Rc::new(Cell::new(Rect::new_empty())),
                height: 0.0,
            },
            content,
            || TableViewportColors {
                fill: Appearance::Dark.dark_row_color(),
                border: Appearance::Dark.border_color(),
            },
        )),
    };

    Area(widget)
}

fn wheel(phase: TouchPhase) -> Event<'static> {
    const DELTA: MouseScrollDelta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, STEP));
    wheel_event(&DELTA, phase)
}

fn wheel_event(delta: &MouseScrollDelta, phase: TouchPhase) -> Event<'_> {
    Event::MouseWheel {
        delta,
        phase,
        source: ScrollSource::Unknown,
    }
}

#[test]
fn the_innermost_overflowing_area_owns_the_wheel_even_at_its_edge() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);
    for outer_kind in [Kind::Viewport, Kind::Panel, Kind::Table] {
        for inner_kind in [Kind::Viewport, Kind::Panel, Kind::Table] {
            let (inner, inner_body) = area(inner_kind);
            // A sibling below the inner viewport overflows the outer area.
            // Its window-space position reveals any accidental outer scroll.
            let sibling = Rc::new(Cell::new(Rect::new_empty()));
            let content = Column::new().push(inner).push(Content {
                placed: sibling.clone(),
                height: CONTENT_HEIGHT,
            });
            let mut outer = wrap(outer_kind, content);
            outer.layout(&fonts, bounds).unwrap();
            let sibling_start = sibling.get();
            let inner_start = inner_body.get();
            outer.handle_event(Event::PointerPosition {
                position: Point::new(20.0, 20.0),
            });
            outer.handle_event(wheel(TouchPhase::Started));
            outer.layout(&fonts, bounds).unwrap();
            assert_eq!(
                sibling.get(),
                sibling_start,
                "{outer_kind:?} containing {inner_kind:?}"
            );
            assert_eq!(inner_body.get().top, inner_start.top + STEP as f32);

            // A large movement reaches the child's lower bound. Further
            // motion must stay there, including the final gesture packet.
            let bottom = MouseScrollDelta::PixelDelta(PhysicalPosition::new(
                0.0,
                -f64::from(CONTENT_HEIGHT),
            ));
            outer.handle_event(wheel_event(&bottom, TouchPhase::Moved));
            outer.layout(&fonts, bounds).unwrap();
            let at_edge = inner_body.get();
            let end = outer.handle_event(wheel(TouchPhase::Ended));
            assert!(end.wheel_consumed);
            assert!(!end.needs_redraw);
            let notch = MouseScrollDelta::wheel_steps(0.0, -1.0);
            let at_limit = outer.handle_event(wheel_event(&notch, TouchPhase::Moved));
            assert!(at_limit.wheel_consumed);
            assert!(!at_limit.needs_redraw);
            assert!(!outer.0.frame_request().animation);
            outer.layout(&fonts, bounds).unwrap();
            assert_eq!(inner_body.get(), at_edge);
            assert_eq!(sibling.get(), sibling_start);
        }
    }
}

#[test]
fn a_wide_short_table_leaves_vertical_scrolling_to_its_parent() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);
    let body = Rc::new(Cell::new(Rect::new_empty()));
    let table = wrap(
        Kind::Table,
        Content {
            placed: body.clone(),
            height: HEIGHT * 0.25,
        },
    );
    let sibling = Rc::new(Cell::new(Rect::new_empty()));
    let column = Column::new().push(table).push(Content {
        placed: sibling.clone(),
        height: CONTENT_HEIGHT,
    });
    let mut outer = wrap(Kind::Viewport, column);
    outer.layout(&fonts, bounds).unwrap();
    outer.handle_event(Event::PointerPosition {
        position: Point::new(20.0, 20.0),
    });
    let start = sibling.get();
    let table_left = body.get().left;

    // Both areas receive the zero-distance start. The first real movement
    // decides the owner, which keeps the gesture even when the axis changes.
    let zero = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 0.0));
    assert!(
        !outer
            .handle_event(wheel_event(&zero, TouchPhase::Started))
            .needs_redraw
    );
    let vertical = outer.handle_event(wheel(TouchPhase::Moved));
    assert!(vertical.wheel_consumed && vertical.needs_redraw);
    let horizontal = MouseScrollDelta::PixelDelta(PhysicalPosition::new(STEP, 0.0));
    let end = outer.handle_event(wheel_event(&horizontal, TouchPhase::Ended));
    assert!(end.wheel_consumed);
    assert!(!end.needs_redraw);
    outer.layout(&fonts, bounds).unwrap();
    assert_eq!(sibling.get().top, start.top + STEP as f32);
    assert_eq!(body.get().left, table_left);

    // A fresh horizontal wheel packet goes to the table.
    let next = outer.handle_event(wheel_event(&horizontal, TouchPhase::Moved));
    assert!(next.wheel_consumed && next.needs_redraw);
    outer.layout(&fonts, bounds).unwrap();
    assert_eq!(body.get().left, table_left + STEP as f32);
    assert_eq!(sibling.get().top, start.top + STEP as f32);
}

#[test]
fn each_scroll_wrapper_retains_its_target_through_motion_and_the_final_delta() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);

    for kind in [Kind::Viewport, Kind::Panel, Kind::Table] {
        let (mut widget, placed) = area(kind);
        widget.layout(&fonts, bounds).unwrap();
        let initial_top = placed.get().top;
        widget.handle_event(Event::PointerPosition {
            position: bounds.center(),
        });
        assert!(widget.handle_event(wheel(TouchPhase::Started)).needs_redraw);
        widget.handle_event(Event::CursorLeft);
        assert!(widget.handle_event(wheel(TouchPhase::Moved)).needs_redraw);
        assert!(widget.handle_event(wheel(TouchPhase::Ended)).needs_redraw);
        widget.layout(&fonts, bounds).unwrap();
        assert_eq!(placed.get().top, initial_top + 3.0 * STEP as f32);
        assert!(!widget.handle_event(wheel(TouchPhase::Moved)).needs_redraw);

        // A gesture started outside cannot be acquired partway through.
        widget.handle_event(wheel(TouchPhase::Started));
        widget.handle_event(Event::PointerPosition {
            position: bounds.center(),
        });
        assert!(!widget.handle_event(wheel(TouchPhase::Moved)).needs_redraw);
        assert!(!widget.handle_event(wheel(TouchPhase::Ended)).needs_redraw);
        assert!(widget.handle_event(wheel(TouchPhase::Moved)).needs_redraw);
    }
}

#[test]
fn crossing_sibling_viewports_does_not_transfer_a_gesture_and_blur_releases_it() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH * 2.0, HEIGHT);

    for kind in [Kind::Viewport, Kind::Panel, Kind::Table] {
        let (left, left_rect) = area(kind);
        let (right, right_rect) = area(kind);
        let mut row = Row::new().push(left).push(right);
        row.layout(&fonts, bounds).unwrap();
        let left_start = left_rect.get();
        let right_start = right_rect.get();
        row.handle_event(Event::PointerPosition {
            position: Point::new(left_start.left + 10.0, 20.0),
        });
        row.handle_event(wheel(TouchPhase::Started));
        row.handle_event(Event::PointerPosition {
            position: Point::new(right_start.left + 10.0, 20.0),
        });
        row.handle_event(wheel(TouchPhase::Moved));
        row.layout(&fonts, bounds).unwrap();
        assert_eq!(left_rect.get().top, left_start.top + 2.0 * STEP as f32);
        assert_eq!(right_rect.get().top, right_start.top);

        // Neither area owns keyboard focus. Blur still needs to reach both.
        row.handle_event(Event::Focused(false));
        row.handle_event(wheel(TouchPhase::Moved));
        row.layout(&fonts, bounds).unwrap();
        assert_eq!(left_rect.get().top, left_start.top + 2.0 * STEP as f32);
        assert_eq!(right_rect.get().top, right_start.top + STEP as f32);
    }
}

#[test]
fn blurring_a_collection_cancels_wheels_without_new_control_focus_notifications() {
    struct Probe(Rc<Cell<bool>>, Rc<Cell<bool>>);

    impl Widget<()> for Probe {
        fn handle_event(&mut self, event: Event<'_>) -> Update<()> {
            match event {
                Event::Focused(false) => self.0.set(true),
                Event::MouseWheel {
                    phase: TouchPhase::Cancelled,
                    ..
                } => self.1.set(true),
                _ => {}
            }

            Update::none()
        }
    }

    // A suggestion menu can transfer native focus away from an otherwise
    // unfocused field. Delivering a new Focused(false) there would close that
    // menu immediately; wheel cleanup must not change its focus protocol.
    let focus_notification = Rc::new(Cell::new(false));
    let wheel_cancelled = Rc::new(Cell::new(false));
    let mut row = Row::new().push(Probe(focus_notification.clone(), wheel_cancelled.clone()));
    row.handle_event(Event::Focused(false));
    assert!(!focus_notification.get());
    assert!(wheel_cancelled.get());
}
