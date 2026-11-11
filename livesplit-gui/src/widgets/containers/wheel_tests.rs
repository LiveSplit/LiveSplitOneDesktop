//! Wheel targeting through real scroll wrappers and collection dispatch.
//!
//! CPU children expose their placed bounds, so tests observe actual scrolling
//! without native windows or private offset access. The owner supplies logical
//! positions and complete phase streams; lifecycle loss must release all areas,
//! including those without keyboard focus.

use crate::{
    FontContext, GuiResult,
    graphics::{Point, Rect, text::FontMgr},
    input::{MouseScrollDelta, ScrollSource, TouchPhase},
    theme::Appearance,
    widgets::{
        Event, Insets, Measure, Update, Widget,
        containers::{Row, ScrollPanel, ScrollViewport, TableViewport, TableViewportColors},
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

#[derive(Clone, Copy)]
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

    (Area(widget), placed)
}

fn wheel(phase: TouchPhase) -> Event<'static> {
    const DELTA: MouseScrollDelta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, STEP));
    Event::MouseWheel {
        delta: &DELTA,
        phase,
        source: ScrollSource::Unknown,
    }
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
