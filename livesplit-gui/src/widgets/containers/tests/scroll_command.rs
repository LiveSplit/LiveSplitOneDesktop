//! Windowless scroll intentions through real single and nested viewports.
//!
//! Probes report placed bounds, not private scroll offsets. Text-field tests own
//! composition and selection admission; these fixtures own viewport consumption,
//! fixed headers and clamping without a display, clipboard or frame loop.

use crate::{
    FontContext, GuiResult,
    appearance::theme::Appearance,
    graphics::{Color, Rect, text::FontMgr},
    text::editor::{EditCommand, Movement, ScrollTarget},
    widgets::{
        Event, Insets, Measure, ScrollRequest, Update, Widget,
        containers::{ScrollPanel, ScrollViewport, TableViewport, TableViewportColors},
    },
};
use accesskit::{Action, ActionRequest, NodeId, TreeId};
use std::{cell::Cell, rc::Rc};

// Logical pixels: several pages of content, a fixed header, and enough width to
// avoid horizontal overflow. A short body also exercises boundary consumption.
const WIDTH: f32 = 180.0;
const HEIGHT: f32 = 100.0;
const CONTENT_HEIGHT: f32 = HEIGHT * 4.0;
const HEADER_HEIGHT: f32 = 24.0;
const SHORT_HEIGHT: f32 = 20.0;
const TABLE_BORDER: f32 = 1.0;

#[derive(Clone, Copy, Debug)]
enum Kind {
    Viewport,
    Panel,
    Table,
}

const KINDS: [Kind; 3] = [Kind::Viewport, Kind::Panel, Kind::Table];

struct Editor {
    placed: Rc<Cell<Rect>>,
    height: f32,
    focused: bool,
}

impl Widget<()> for Editor {
    fn handle_event(&mut self, event: Event<'_>) -> Update<()> {
        if let Event::Edit {
            command:
                EditCommand::Move {
                    movement: Movement::PageDown,
                    ..
                },
            viewport: Some(viewport),
            ..
        } = event
            && self.focused
        {
            let mut update = Update::redraw();
            update.scroll_request = Some(ScrollRequest::ByAndReveal {
                delta: viewport.height(),
                rect: Rect::from_xywh(
                    viewport.left,
                    viewport.bottom + SHORT_HEIGHT,
                    SHORT_HEIGHT,
                    SHORT_HEIGHT,
                ),
            });
            return update;
        }

        if let Event::Edit {
            command: EditCommand::Scroll(target),
            ..
        } = event
            && self.focused
        {
            Update::scroll(target)
        } else {
            Update::none()
        }
    }

    /// An assistive technology's text selection deep in the editor, which
    /// the editor reveals, as selectable Markdown does.
    fn handle_accessibility_action(&mut self, _: &[usize], request: &ActionRequest) -> Update<()> {
        if request.action != Action::SetTextSelection {
            return Update::none();
        }

        let placed = self.placed.get();
        let mut update = Update::redraw();
        update.scroll_request = Some(ScrollRequest::ByAndReveal {
            delta: 0.0,
            rect: Rect::from_xywh(
                placed.left,
                placed.bottom - SHORT_HEIGHT,
                SHORT_HEIGHT,
                SHORT_HEIGHT,
            ),
        });
        update
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.focused.then(|| {
            Rect::from_xywh(
                self.placed.get().left,
                self.placed.get().top,
                SHORT_HEIGHT,
                SHORT_HEIGHT,
            )
        })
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

/// A tall outer child containing a constrained inner viewport. Its placement
/// exposes accidental scrolling/revealing by the outer viewport after delivery.
struct Nested {
    viewport: Box<dyn Widget<()>>,
    placed: Rc<Cell<Rect>>,
}

impl Widget<()> for Nested {
    fn handle_event(&mut self, event: Event<'_>) -> Update<()> {
        self.viewport.handle_event(event)
    }

    fn has_focus(&self) -> bool {
        self.viewport.has_focus()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.viewport.focused_rect()
    }

    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: CONTENT_HEIGHT,
        })
    }

    fn layout(&mut self, fonts: &FontContext, rect: Rect) -> GuiResult<()> {
        self.placed.set(rect);
        self.viewport.layout(
            fonts,
            Rect::from_xywh(rect.left, rect.top, rect.width(), HEIGHT),
        )
    }
}

fn viewport(kind: Kind, child: impl Widget<()> + 'static) -> Box<dyn Widget<()>> {
    let mut style = Appearance::Dark.panel_style();
    style.viewport_padding = 0.0;
    style.content_padding = Insets::default();

    match kind {
        Kind::Viewport => Box::new(ScrollViewport::new(style, child)),
        Kind::Panel => Box::new(ScrollPanel::new(style, child)),
        Kind::Table => Box::new(TableViewport::new(
            style,
            0.0,
            Editor {
                placed: Rc::default(),
                height: HEADER_HEIGHT,
                focused: false,
            },
            child,
            || TableViewportColors {
                fill: Color::TRANSPARENT,
                border: Color::TRANSPARENT,
            },
        )),
    }
}

#[track_caller]
fn scroll(widget: &mut dyn Widget<()>, target: ScrollTarget) -> bool {
    let update = widget.handle_event(Event::Edit {
        command: EditCommand::Scroll(target),
        repeat: true,
        kill_buffer: &Default::default(),
        viewport: None,
    });

    assert!(
        update.scroll_request.is_none(),
        "the nearest viewport consumes the request"
    );

    assert!(update.message.is_none());
    update.needs_redraw
}

#[test]
fn scroll_commands_page_by_visible_content_and_clamp_without_extra_redraws() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);

    for kind in KINDS {
        let placed = Rc::new(Cell::new(Rect::new_empty()));

        let mut widget = viewport(
            kind,
            Editor {
                placed: placed.clone(),
                height: CONTENT_HEIGHT,
                focused: true,
            },
        );

        widget.layout(&fonts, bounds).unwrap();
        let initial = placed.get();
        let visible_bottom = bounds.bottom
            - if matches!(kind, Kind::Table) {
                TABLE_BORDER
            } else {
                0.0
            };
        let page = visible_bottom - initial.top;

        assert!(scroll(&mut *widget, ScrollTarget::PageDown), "{kind:?}");
        widget.layout(&fonts, bounds).unwrap();
        assert_eq!(placed.get().top, initial.top - page, "{kind:?}");
        assert_eq!(placed.get().left, initial.left);
        assert!(scroll(&mut *widget, ScrollTarget::PageUp));
        widget.layout(&fonts, bounds).unwrap();
        assert_eq!(placed.get(), initial);

        assert!(scroll(&mut *widget, ScrollTarget::DocumentEnd));
        widget.layout(&fonts, bounds).unwrap();
        assert_eq!(placed.get().bottom, visible_bottom, "{kind:?}");
        assert!(!scroll(&mut *widget, ScrollTarget::DocumentEnd));
        assert!(!scroll(&mut *widget, ScrollTarget::PageDown));
        assert!(scroll(&mut *widget, ScrollTarget::PageUp));
        widget.layout(&fonts, bounds).unwrap();
        assert_eq!(placed.get().bottom, visible_bottom + page);

        assert!(scroll(&mut *widget, ScrollTarget::DocumentStart));
        widget.layout(&fonts, bounds).unwrap();
        assert_eq!(placed.get(), initial);
        assert!(!scroll(&mut *widget, ScrollTarget::DocumentStart));
        assert!(!scroll(&mut *widget, ScrollTarget::PageUp));
    }
}

#[test]
fn nested_viewports_stop_scroll_requests_even_at_boundaries_or_without_overflow() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);

    for outer in KINDS {
        for inner in KINDS {
            for height in [SHORT_HEIGHT, CONTENT_HEIGHT] {
                let body = Rc::new(Cell::new(Rect::new_empty()));
                let nested = Rc::new(Cell::new(Rect::new_empty()));

                let mut widget = viewport(
                    outer,
                    Nested {
                        viewport: viewport(
                            inner,
                            Editor {
                                placed: body.clone(),
                                height,
                                focused: true,
                            },
                        ),
                        placed: nested.clone(),
                    },
                );

                widget.layout(&fonts, bounds).unwrap();
                let initial_outer = nested.get();
                let initial_body = body.get();

                assert_eq!(
                    scroll(&mut *widget, ScrollTarget::DocumentEnd),
                    height == CONTENT_HEIGHT
                );

                widget.layout(&fonts, bounds).unwrap();
                assert_eq!(nested.get(), initial_outer, "{outer:?} / {inner:?}");
                assert_eq!(body.get().top < initial_body.top, height == CONTENT_HEIGHT);
                assert!(!scroll(&mut *widget, ScrollTarget::DocumentEnd));
                widget.layout(&fonts, bounds).unwrap();
                assert_eq!(nested.get(), initial_outer);
                scroll(&mut *widget, ScrollTarget::DocumentStart);
                widget.layout(&fonts, bounds).unwrap();
                assert_eq!(nested.get(), initial_outer);
                assert_eq!(body.get(), initial_body);
            }
        }
    }
}

#[test]
fn caret_page_reveal_stays_in_the_nearest_nested_viewport() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);

    for outer in KINDS {
        for inner in KINDS {
            for height in [SHORT_HEIGHT, CONTENT_HEIGHT] {
                let body = Rc::new(Cell::new(Rect::new_empty()));
                let nested = Rc::new(Cell::new(Rect::new_empty()));

                let mut widget = viewport(
                    outer,
                    Nested {
                        viewport: viewport(
                            inner,
                            Editor {
                                placed: body.clone(),
                                height,
                                focused: true,
                            },
                        ),
                        placed: nested.clone(),
                    },
                );

                widget.layout(&fonts, bounds).unwrap();
                let initial_outer = nested.get();
                let initial_body = body.get();
                let update = widget.handle_event(Event::Edit {
                    command: EditCommand::Move {
                        movement: Movement::PageDown,
                        extend: false,
                    },
                    repeat: false,
                    kill_buffer: &Default::default(),
                    viewport: None,
                });
                assert!(update.needs_redraw);
                assert!(update.scroll_request.is_none());
                widget.layout(&fonts, bounds).unwrap();
                assert_eq!(nested.get(), initial_outer, "{outer:?} / {inner:?}");
                assert_eq!(body.get().top < initial_body.top, height == CONTENT_HEIGHT);
            }
        }
    }
}

#[test]
fn nested_edit_clips_intersect_and_a_fully_clipped_field_stays_clipped() {
    let buffer = Default::default();

    let event = Event::Edit {
        command: EditCommand::Move {
            movement: Movement::PageDown,
            extend: false,
        },
        repeat: false,
        kill_buffer: &buffer,
        viewport: None,
    };

    let event = event
        .with_edit_viewport(Rect::from_xywh(10.0, 20.0, WIDTH, HEIGHT))
        .with_edit_viewport(Rect::from_xywh(20.0, 10.0, WIDTH, HEIGHT));
    let Event::Edit { viewport, .. } = event.clone() else {
        panic!("the event stays an edit")
    };

    assert_eq!(
        viewport,
        Some(Rect::new(20.0, 20.0, 10.0 + WIDTH, 10.0 + HEIGHT))
    );

    let event = event
        .with_edit_viewport(Rect::from_xywh(0.0, HEIGHT * 2.0, WIDTH, HEIGHT))
        .with_edit_viewport(Rect::from_wh(WIDTH, HEIGHT));
    let Event::Edit { viewport, .. } = event else {
        panic!("the event stays an edit")
    };
    assert!(viewport.unwrap().is_empty());
}

#[test]
fn a_reveal_from_an_accessibility_action_scrolls_the_nearest_viewport() {
    // An assistive technology selects text at the end of tall content. The
    // child asks to reveal it, which the viewport applies as for keyboard
    // movement, rather than dropping the request.
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);

    for kind in KINDS {
        let body = Rc::new(Cell::new(Rect::new_empty()));
        let mut widget = viewport(
            kind,
            Editor {
                placed: body.clone(),
                height: CONTENT_HEIGHT,
                focused: true,
            },
        );
        widget.layout(&fonts, bounds).unwrap();
        let initial = body.get();

        // Tables put the body second, after their header.
        let path: &[usize] = match kind {
            Kind::Table => &[1],
            Kind::Viewport | Kind::Panel => &[],
        };
        let update = widget.handle_accessibility_action(
            path,
            &ActionRequest {
                action: Action::SetTextSelection,
                target_tree: TreeId::ROOT,
                target_node: NodeId(0),
                data: None,
            },
        );
        assert!(update.needs_redraw, "{kind:?}");
        assert!(update.scroll_request.is_none(), "{kind:?}");
        widget.layout(&fonts, bounds).unwrap();
        assert!(body.get().top < initial.top, "{kind:?}");
    }
}
