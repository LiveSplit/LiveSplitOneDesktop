//! Windowless scroll intentions through real single and nested viewports.
//!
//! Probes report placed bounds, not private scroll offsets. Text-field tests own
//! composition and selection admission; these fixtures own viewport consumption,
//! fixed headers and clamping without a display, clipboard or frame loop.

use crate::{
    ClickSettings, FontContext, GuiResult, Window,
    appearance::theme::{Appearance, Motion},
    graphics::{Color, Point, Rect, text::FontMgr},
    interaction::events::{ElementState, Key, KeyEvent, ModifiersState, MouseButton, NamedKey},
    text::editor::{EditCommand, Movement, ScrollTarget},
    widgets::{
        Column, Event, Flexible, Insets, Measure, PanelStyle, PercentageHandle, PercentageSlider,
        ScrollRequest, SelectableList, SelectableListHandle, SelectableListItem, TabStart, Toggle,
        ToggleHandle, Update, Widget,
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

    fn tab_start(&self) -> Option<TabStart> {
        self.viewport.tab_start()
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

fn scroll_style() -> PanelStyle {
    // These checks observe destinations immediately. Animation timing and
    // ownership during a glide are tested with explicit frame timestamps.
    let mut style = Appearance::Dark.with_motion(Motion::Reduced).panel_style();
    style.viewport_padding = 0.0;
    style.content_padding = Insets::default();
    style
}

fn viewport(kind: Kind, child: impl Widget<()> + 'static) -> Box<dyn Widget<()>> {
    let style = scroll_style();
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

fn press(widget: &mut dyn Widget<()>, key: NamedKey) -> Update<()> {
    widget.handle_event(Event::KeyboardInput(&KeyEvent::press_for_tests(key)))
}

#[test]
fn unhandled_navigation_scrolls_the_innermost_pane_that_can_move() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);

    for outer in KINDS {
        for inner in KINDS {
            let body = Rc::new(Cell::new(Rect::new_empty()));
            let nested = Rc::new(Cell::new(Rect::new_empty()));
            let mut widget = viewport(
                outer,
                Nested {
                    viewport: viewport(
                        inner,
                        Editor {
                            placed: body.clone(),
                            height: CONTENT_HEIGHT,
                            focused: true,
                        },
                    ),
                    placed: nested.clone(),
                },
            );
            widget.layout(&fonts, bounds).unwrap();
            let outer_start = nested.get();
            let inner_start = body.get();

            // The first step moves only the inner body. A second step must
            // keep going even after its focused descendant has left the clip.
            for steps in [1.0, 2.0] {
                assert!(press(&mut *widget, NamedKey::ArrowDown).key_handled);
                widget.layout(&fonts, bounds).unwrap();
                assert_eq!(nested.get(), outer_start);
                assert_eq!(body.get().top, inner_start.top - steps * 40.0);
            }
            assert!(press(&mut *widget, NamedKey::ArrowUp).needs_redraw);

            // Deliver an explicit request to put just the inner pane at its
            // lower limit. The next unhandled page can reach the outer pane.
            scroll(&mut *widget, ScrollTarget::DocumentEnd);
            widget.layout(&fonts, bounds).unwrap();
            let inner_end = body.get().top - nested.get().top;
            let outer_page = bounds.bottom
                - outer_start.top
                - if matches!(outer, Kind::Table) {
                    TABLE_BORDER
                } else {
                    0.0
                };
            assert!(press(&mut *widget, NamedKey::PageDown).key_handled);
            widget.layout(&fonts, bounds).unwrap();
            assert_eq!(nested.get().top, outer_start.top - outer_page);
            assert_eq!(body.get().top - nested.get().top, inner_end);

            // Reversing can move the inner pane again.
            assert!(press(&mut *widget, NamedKey::PageUp).key_handled);
            widget.layout(&fonts, bounds).unwrap();
            assert_eq!(nested.get().top, outer_start.top - outer_page);
            assert!(body.get().top - nested.get().top > inner_end);
        }
    }
}

#[track_caller]
fn click(widget: &mut dyn Widget<()>, window: &Window, position: Point) {
    for state in [ElementState::Pressed, ElementState::Released] {
        widget.handle_event(Event::MouseInput {
            state,
            button: MouseButton::Left,
            position: Some(position),
            window,
            click_settings: ClickSettings::SINGLE,
        });
    }
}

#[test]
fn focused_pane_takes_precedence_over_a_press_in_its_sibling() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT * 2.0);
    let first = Rc::new(Cell::new(Rect::new_empty()));
    let second = Rc::new(Cell::new(Rect::new_empty()));
    let toggle = ToggleHandle::new(false);
    let pane = |content: Column<()>, placed: Rc<Cell<Rect>>| {
        Flexible::new(ScrollViewport::new(
            scroll_style(),
            content.push(Editor {
                placed,
                height: CONTENT_HEIGHT,
                focused: false,
            }),
        ))
        .grow(1.0)
        .shrink(1.0)
        .min_height(0.0)
    };
    let mut root = Column::with_scroll_body(pane(
        Column::new().push(Toggle::new_with_style(
            "",
            toggle.clone(),
            Appearance::Dark.toggle_style(),
        )),
        first.clone(),
    ))
    .push(pane(Column::new(), second.clone()));
    root.layout(&fonts, bounds).unwrap();
    let first_top = first.get().top;
    let second_top = second.get().top;
    click(
        &mut root,
        &Window::for_widget_test(),
        Point::new(WIDTH / 2.0, second_top + 1.0),
    );
    root.handle_event(Event::PointerPosition {
        position: Point::new(WIDTH / 2.0, 1.0),
    });
    assert!(press(&mut root, NamedKey::ArrowDown).key_handled);
    root.layout(&fonts, bounds).unwrap();
    assert_eq!(first.get().top, first_top);
    assert_eq!(second.get().top, second_top - 40.0);

    // Focusing the toggle via accessibility does not generate another press.
    // Its ancestor now owns unhandled arrows, while the toggle itself owns Space.
    root.handle_accessibility_action(
        &[0, 0],
        &ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: NodeId(0),
            data: None,
        },
    );
    assert!(press(&mut root, NamedKey::ArrowDown).key_handled);
    root.layout(&fonts, bounds).unwrap();
    assert_eq!(first.get().top, first_top - 40.0);
    assert_eq!(second.get().top, second_top - 40.0);
    let space = KeyEvent::press_for_tests(Key::Character(" ".into()));
    assert!(root.handle_event(Event::KeyboardInput(&space)).key_handled);
    assert!(toggle.get());
    root.layout(&fonts, bounds).unwrap();
    assert_eq!(first.get().top, first_top - 40.0);
}

#[test]
fn clicked_content_routes_pages_through_its_ancestors_without_taking_focus() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);
    let window = Window::for_widget_test();
    for inner in KINDS {
        let placed = Rc::new(Cell::new(Rect::new_empty()));
        let outer = Rc::new(Cell::new(Rect::new_empty()));
        let mut root = Column::with_scroll_body(
            Flexible::new(ScrollViewport::new(
                scroll_style(),
                Nested {
                    viewport: viewport(
                        inner,
                        Editor {
                            placed: placed.clone(),
                            height: CONTENT_HEIGHT,
                            focused: false,
                        },
                    ),
                    placed: outer.clone(),
                },
            ))
            .grow(1.0)
            .shrink(1.0)
            .min_height(0.0),
        );
        root.layout(&fonts, bounds).unwrap();
        let initial_outer = outer.get().top;
        let initial_inner = placed.get().top;

        // A table's header and body are separate hit regions. Start inside
        // the body, then move the pointer away before pressing any keys.
        let position = Point::new(WIDTH / 2.0, HEIGHT / 2.0);
        click(&mut root, &window, position);
        let start = root
            .tab_start()
            .expect("the press has an in-tree starting point");
        root.handle_event(Event::CursorLeft);
        let space = KeyEvent::press_for_tests(Key::Character(" ".into()));
        assert!(root.handle_event(Event::KeyboardInput(&space)).key_handled);
        root.layout(&fonts, bounds).unwrap();
        assert_eq!(outer.get().top, initial_outer);
        assert!(placed.get().top < initial_inner);
        root.handle_event(Event::ModifiersChanged(ModifiersState::SHIFT));
        assert!(root.handle_event(Event::KeyboardInput(&space)).key_handled);
        root.layout(&fonts, bounds).unwrap();
        assert_eq!(placed.get().top, initial_inner);
        root.handle_event(Event::ModifiersChanged(ModifiersState::empty()));

        // The inner pane reaches its edge first. Only then may its ancestor
        // consume a subsequent page, even though no control acquired focus.
        for step in 0..8 {
            if outer.get().top < initial_outer {
                break;
            }
            let update = press(&mut root, NamedKey::PageDown);
            assert!(
                update.key_handled,
                "{inner:?} page {step}, outer {:?} from {initial_outer}, inner {:?} from {initial_inner}",
                outer.get(),
                placed.get()
            );
            root.layout(&fonts, bounds).unwrap();
        }
        assert!(outer.get().top < initial_outer, "{inner:?}");
        assert!(!root.has_focus());
        assert_eq!(root.tab_start(), Some(start));
    }
}

#[test]
fn pane_navigation_requires_focus_and_an_unmodified_press() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);
    for kind in KINDS {
        for focused in [false, true] {
            let placed = Rc::new(Cell::new(Rect::new_empty()));
            let mut widget = viewport(
                kind,
                Editor {
                    placed: placed.clone(),
                    height: CONTENT_HEIGHT,
                    focused,
                },
            );
            widget.layout(&fonts, bounds).unwrap();
            let initial = placed.get();
            for modifiers in [
                ModifiersState::SHIFT,
                ModifiersState::CONTROL,
                ModifiersState::ALT,
                ModifiersState::META,
            ] {
                widget.handle_event(Event::ModifiersChanged(modifiers));
                assert!(!press(&mut *widget, NamedKey::PageDown).needs_redraw);
                assert!(!press(&mut *widget, NamedKey::ArrowDown).needs_redraw);
            }
            widget.handle_event(Event::ModifiersChanged(ModifiersState::empty()));
            let mut release = KeyEvent::press_for_tests(NamedKey::PageDown);
            release.state = ElementState::Released;
            assert!(
                !widget
                    .handle_event(Event::KeyboardInput(&release))
                    .needs_redraw
            );
            assert!(!press(&mut *widget, NamedKey::PageUp).needs_redraw);
            widget.layout(&fonts, bounds).unwrap();
            assert_eq!(placed.get(), initial);
            assert_eq!(
                press(&mut *widget, NamedKey::PageDown).needs_redraw,
                focused
            );
        }
    }
}

#[test]
fn controls_keep_activation_and_navigation_even_at_their_limits() {
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(WIDTH, HEIGHT);
    let look = Appearance::Dark;
    for kind in KINDS {
        let toggle = ToggleHandle::new(false);
        let value = PercentageHandle::new(0.01);
        let rows = SelectableListHandle::new(
            [SelectableListItem::new("a"), SelectableListItem::new("b")],
            Some(0),
        );
        let marker = Rc::new(Cell::new(Rect::new_empty()));
        let mut widget = viewport(
            kind,
            Column::new()
                .push(Toggle::new_with_style(
                    "",
                    toggle.clone(),
                    look.toggle_style(),
                ))
                .push(PercentageSlider::new(
                    value.clone(),
                    "",
                    "%",
                    look.slider_style(),
                ))
                .push(SelectableList::new_with_style(
                    rows.clone(),
                    look.selectable_list_style(),
                ))
                .push(Editor {
                    placed: marker.clone(),
                    height: CONTENT_HEIGHT,
                    focused: false,
                }),
        );
        widget.layout(&fonts, bounds).unwrap();
        assert!(widget.focus_first());
        let initial = marker.get();
        let space = KeyEvent::press_for_tests(Key::Character(" ".into()));
        widget.handle_event(Event::KeyboardInput(&space));
        assert!(toggle.get());
        widget.layout(&fonts, bounds).unwrap();
        assert_eq!(marker.get(), initial);

        assert!(widget.advance_focus_within(false));
        widget.layout(&fonts, bounds).unwrap();
        let initial = marker.get();
        for key in [NamedKey::ArrowDown, NamedKey::PageDown, NamedKey::ArrowDown] {
            assert!(press(&mut *widget, key).key_handled);
            assert_eq!(value.fraction(), 0.0);
        }
        widget.layout(&fonts, bounds).unwrap();
        assert_eq!(marker.get(), initial);

        assert!(widget.advance_focus_within(false));
        widget.layout(&fonts, bounds).unwrap();
        assert!(press(&mut *widget, NamedKey::ArrowDown).key_handled);
        assert_eq!(rows.selected(), Some(1));
        widget.layout(&fonts, bounds).unwrap();

        // A table may reveal the newly focused row. At the final row another
        // arrow should do nothing, even with more content below the list.
        let initial = marker.get();
        assert!(!press(&mut *widget, NamedKey::ArrowDown).needs_redraw);
        widget.layout(&fonts, bounds).unwrap();
        assert_eq!(marker.get(), initial);
        assert!(press(&mut *widget, NamedKey::PageDown).needs_redraw);
        widget.layout(&fonts, bounds).unwrap();
        assert!(marker.get().top < initial.top);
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
