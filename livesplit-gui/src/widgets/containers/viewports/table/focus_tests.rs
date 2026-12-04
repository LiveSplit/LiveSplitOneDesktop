//! Windowless header/body focus traversal and accessibility identity.
//! Real buttons supply header focus. Deterministic body cells isolate scroll
//! policy; real editor action/IME behavior is covered by the text-input tests.

use crate::{
    appearance::theme::Appearance,
    graphics::text::FontMgr,
    interaction::events::{KeyEvent, MouseScrollDelta, ScrollSource, TouchPhase},
    widgets::{
        Button, ButtonData,
        containers::viewports::{scrollbar::Direction, table::*},
    },
};
use accesskit::{Action, ActionRequest, Role, TreeId};
use dpi::PhysicalPosition;
use std::time::{Duration, Instant};

#[derive(Clone)]
struct Target(&'static str);
impl ButtonData for Target {
    fn label(&self) -> &str {
        self.0
    }
}

#[test]
fn header_and_body_traverse_as_distinct_focus_groups_with_unique_accessible_paths() {
    let appearance = Appearance::Dark;

    let mut panel = TableViewport::new(
        appearance.panel_style(),
        320.0,
        Button::with_style(Target("fixture.header"), appearance.button_style()).opens_menu(),
        Button::with_style(Target("fixture.body"), appearance.button_style()).opens_menu(),
        || TableViewportColors {
            fill: Color::TRANSPARENT,
            border: Color::TRANSPARENT,
        },
    );

    let rect = Rect::from_wh(320.0, 160.0);
    panel
        .layout(&FontContext::new(FontMgr::new()), rect)
        .unwrap();
    assert!(panel.focus_first());
    assert!(panel.header.has_focus() && !panel.body.has_focus());
    assert!(panel.advance_focus_within(false));
    assert!(!panel.header.has_focus() && panel.body.has_focus());
    assert!(!panel.advance_focus_within(false));
    assert!(!panel.has_focus());
    panel.focus_last();
    assert!(panel.advance_focus_within(true));
    assert!(panel.header.has_focus() && !panel.body.has_focus());
    assert!(!panel.advance_focus_within(true));
    assert!(!panel.has_focus());

    let mut builder = AccessibilityBuilder::new("fixture", rect);
    let mut nodes = Vec::new();
    panel.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let (tree, paths) = builder.finish(nodes).into_parts();
    let buttons: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .collect();
    assert_eq!(buttons.len(), 2);
    assert_ne!(paths.get(&buttons[0].0), paths.get(&buttons[1].0));

    for (index, (id, _)) in buttons.into_iter().enumerate() {
        let request = ActionRequest {
            action: Action::Focus,
            target_node: *id,
            target_tree: TreeId::ROOT,
            data: None,
        };

        if index == 1 {
            // Activating an ordinary unfocused button does not acquire focus;
            // the already focused header must remain the keyboard target.
            panel.handle_accessibility_action(
                paths.get(id).unwrap(),
                &ActionRequest {
                    action: Action::Click,
                    ..request.clone()
                },
            );
            assert!(panel.header.has_focus() && !panel.body.has_focus());
        }

        panel.handle_accessibility_action(paths.get(id).unwrap(), &request);
        assert_eq!(panel.header.has_focus(), index == 0);
        assert_eq!(panel.body.has_focus(), index == 1);
    }
}

// Logical points: three tall cells overflow the viewport. At this wheel offset
// the old cell is hidden and its next sibling is only partly visible.
const CELL_HEIGHT: f32 = 80.0;
const CELL_COUNT: usize = 3;
const SCROLLED_VIEWPORT_SIZE: (f32, f32) = (320.0, 160.0);
const WHEEL_DISTANCE: f64 = CELL_HEIGHT as f64 * 1.5;

struct Cells {
    focused: Option<usize>,
    rect: Rect,
}

impl Widget<Target> for Cells {
    fn handle_event(&mut self, _: Event<'_>) -> Update<Target> {
        Update::none()
    }

    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: CELL_HEIGHT * CELL_COUNT as f32,
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn has_focus(&self) -> bool {
        self.focused.is_some()
    }

    fn clear_focus(&mut self) -> bool {
        self.focused.take().is_some()
    }

    fn focused_rect(&self) -> Option<Rect> {
        self.focused.map(|index| {
            Rect::from_xywh(
                self.rect.left,
                self.rect.top + index as f32 * CELL_HEIGHT,
                self.rect.width(),
                CELL_HEIGHT,
            )
        })
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<Target> {
        let [index] = path else { return Update::none() };

        if *index >= CELL_COUNT {
            return Update::none();
        }

        match request.action {
            Action::Focus | Action::Click => {
                let changed = self.focused != Some(*index);
                self.focused = Some(*index);
                Update::redraw_if(changed)
            }
            // The message represents an accepted model edit, which leaves the
            // focused cell unchanged. Parsing its payload is not scroll policy.
            Action::SetValue | Action::SetTextSelection => Update {
                needs_redraw: true,
                message: Some(Target("fixture.updated")),
                ..Update::none()
            },
            _ => Update::none(),
        }
    }
}

#[track_caller]
fn scrolled_cells() -> TableViewport<Target, impl Fn() -> TableViewportColors> {
    let appearance = Appearance::Dark;
    let mut panel = TableViewport::new(
        appearance.panel_style(),
        SCROLLED_VIEWPORT_SIZE.0,
        Button::with_style(Target("fixture.header"), appearance.button_style()),
        Cells {
            focused: Some(0),
            rect: Rect::new_empty(),
        },
        || TableViewportColors {
            fill: Color::TRANSPARENT,
            border: Color::TRANSPARENT,
        },
    );

    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(SCROLLED_VIEWPORT_SIZE.0, SCROLLED_VIEWPORT_SIZE.1);
    panel.layout(&fonts, bounds).unwrap();

    panel.handle_event(Event::PointerPosition {
        position: panel.content_rect.center(),
    });

    let delta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -WHEEL_DISTANCE));
    panel.handle_event(Event::MouseWheel {
        delta: &delta,
        phase: TouchPhase::Moved,
        source: ScrollSource::Unknown,
    });

    panel.layout(&fonts, bounds).unwrap();

    assert!(panel.scroll_y.offset() > CELL_HEIGHT);
    assert!(panel.body.focused_rect().unwrap().bottom < panel.content_rect.top);

    panel
}

#[test]
fn non_focusing_accessibility_actions_and_stale_paths_preserve_table_scroll() {
    let cases: [(Action, &[usize]); 3] = [
        (Action::SetValue, &[1, 1]),
        (Action::SetTextSelection, &[1, 1]),
        (Action::Click, &[1, CELL_COUNT]),
    ];

    for (action, path) in cases {
        let mut panel = scrolled_cells();
        let previous_offset = panel.scroll_y.offset();
        let previous_focus = panel.body.focused_rect();

        let update = panel.handle_accessibility_action(
            path,
            &ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: NodeId(0),
                data: None,
            },
        );

        assert_eq!(update.message.is_some(), action != Action::Click);
        assert_eq!(panel.scroll_y.offset(), previous_offset);
        assert_eq!(panel.body.focused_rect(), previous_focus);
    }
}

#[test]
fn accessibility_focus_changes_within_the_body_reveal_the_new_cell() {
    for action in [Action::Click, Action::Focus] {
        let mut panel = scrolled_cells();
        let previous_offset = panel.scroll_y.offset();
        let previous_focus = panel.body.focused_rect();

        let update = panel.handle_accessibility_action(
            &[1, 1],
            &ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: NodeId(0),
                data: None,
            },
        );

        assert!(update.needs_redraw);
        assert!(panel.scroll_y.offset() < previous_offset);
        assert_ne!(panel.body.focused_rect(), previous_focus);

        panel
            .layout(
                &FontContext::new(FontMgr::new()),
                Rect::from_wh(SCROLLED_VIEWPORT_SIZE.0, SCROLLED_VIEWPORT_SIZE.1),
            )
            .unwrap();

        let focused = panel.body.focused_rect().unwrap();
        assert!(focused.top >= panel.content_rect.top);
        assert!(focused.bottom <= panel.content_rect.bottom);
    }

    // Explicitly focusing the already-focused cell still asks to reveal it.
    let mut panel = scrolled_cells();
    assert!(
        panel
            .handle_accessibility_action(
                &[1, 0],
                &ActionRequest {
                    action: Action::Focus,
                    target_tree: TreeId::ROOT,
                    target_node: NodeId(0),
                    data: None,
                }
            )
            .needs_redraw
    );
    assert_eq!(panel.scroll_y.offset(), 0.0);
}

#[test]
fn wheel_glides_advance_on_frames_and_a_focus_reveal_cancels_them() {
    // Longer than any wheel glide (Chrome's longest is 200 ms).
    const SETTLED: Duration = Duration::from_secs(1);
    let mut panel = scrolled_cells();
    let start = panel.scroll_y.offset();
    let now = Instant::now();

    // A notch toward the start glides over frames and then stops asking for
    // them.
    panel
        .glide_y
        .push(-40.0, panel.scroll_y.offset(), panel.scroll_y.max_offset());
    assert!(panel.frame_request().animation);
    panel.advance_glides(now);
    panel.advance_glides(now + SETTLED);
    assert_eq!(panel.scroll_y.offset(), start - 40.0);
    assert!(!panel.frame_request().animation);

    // Revealing the focused cell above the viewport is an explicit move: it
    // stops a glide in progress, which then never moves the table again.
    panel
        .glide_y
        .push(200.0, panel.scroll_y.offset(), panel.scroll_y.max_offset());
    panel.request_scroll_to_focus();
    assert!(panel.flush_pending_scroll_to_focus());
    let revealed = panel.scroll_y.offset();
    assert!(!panel.frame_request().animation);
    assert!(!panel.advance_glides(now + SETTLED * 2));
    assert_eq!(panel.scroll_y.offset(), revealed);
}

/// A body whose rows are wider than the viewport, focused on a cell that ends
/// halfway along its first row, as a right-aligned time column might. (A cell
/// at the very end is clear of the scrollbar at the furthest scroll offset
/// only because callers leave the scrollbar's lane free there.)
struct TrailingCell {
    rect: Rect,
}

// Logical points: a trailing cell narrower than the viewport, in rows wider
// and taller than it.
const TRAILING_CELL_WIDTH: f32 = 60.0;
const WIDE_CONTENT_WIDTH: f32 = 3.0 * SCROLLED_VIEWPORT_SIZE.0;

impl Widget<Target> for TrailingCell {
    fn handle_event(&mut self, _: Event<'_>) -> Update<Target> {
        Update::none()
    }

    fn measure(&mut self, _: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: CELL_HEIGHT * CELL_COUNT as f32,
        })
    }

    fn layout(&mut self, _: &FontContext, rect: Rect) -> GuiResult<()> {
        self.rect = rect;
        Ok(())
    }

    fn has_focus(&self) -> bool {
        true
    }

    fn focused_rect(&self) -> Option<Rect> {
        Some(Rect::from_xywh(
            self.rect.left + self.rect.width() / 2.0 - TRAILING_CELL_WIDTH,
            self.rect.top,
            TRAILING_CELL_WIDTH,
            CELL_HEIGHT,
        ))
    }
}

#[test]
fn keyboard_steps_animate_each_axis_and_bubble_at_the_pending_bound() {
    let appearance = Appearance::Dark;
    let mut panel = TableViewport::new(
        appearance.panel_style(),
        WIDE_CONTENT_WIDTH,
        Button::with_style(Target("fixture.header"), appearance.button_style()),
        TrailingCell {
            rect: Rect::new_empty(),
        },
        || TableViewportColors {
            fill: Color::TRANSPARENT,
            border: Color::TRANSPARENT,
        },
    );
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(SCROLLED_VIEWPORT_SIZE.0, SCROLLED_VIEWPORT_SIZE.1 / 2.0);
    panel.layout(&fonts, bounds).unwrap();
    let page = panel.content_rect.height();
    assert!(page > 0.0 && page < panel.scroll_y.max_offset());
    let now = Instant::now();
    // Chromium's keyboard curve takes 150 ms from rest, independently on each axis.
    let duration = Duration::from_millis(150);
    let press = |panel: &mut TableViewport<_, _>, key: NamedKey| {
        panel
            .handle_event(Event::KeyboardInput(&KeyEvent::press_for_tests(key)))
            .key_handled
    };

    assert!(press(&mut panel, NamedKey::ArrowRight));
    assert!(press(&mut panel, NamedKey::PageDown));
    assert_eq!(
        (panel.scroll_x.offset(), panel.scroll_y.offset()),
        (0.0, 0.0)
    );
    assert!(panel.frame_request().animation);
    panel.advance_glides(now);
    assert!(panel.advance_glides(now + duration / 2));
    assert!((panel.scroll_x.offset() - 20.0).abs() < 0.1);
    assert!((panel.scroll_y.offset() - page / 2.0).abs() < 0.1);
    panel.advance_glides(now + duration);
    assert_eq!(
        (panel.scroll_x.offset(), panel.scroll_y.offset()),
        (40.0, page)
    );
    assert!(!panel.frame_request().animation);

    // Repeats ahead of the first frame accumulate against the destination.
    // Once that destination reaches the top an enclosing pane can consume
    // the next repeat, even if the inner pane has not painted its final frame.
    assert!(press(&mut panel, NamedKey::ArrowLeft));
    assert!(press(&mut panel, NamedKey::PageUp));
    assert!(!press(&mut panel, NamedKey::PageUp));
    panel.advance_glides(now + duration);
    panel.advance_glides(now + duration * 2);
    assert_eq!(
        (panel.scroll_x.offset(), panel.scroll_y.offset()),
        (0.0, 0.0)
    );
    assert!(!press(&mut panel, NamedKey::PageUp));
    assert!(!press(&mut panel, NamedKey::ArrowLeft));
    assert!(!panel.frame_request().animation);
}

#[test]
fn revealing_a_trailing_cell_keeps_it_clear_of_the_vertical_scrollbar() {
    let appearance = Appearance::Dark;
    let mut panel = TableViewport::new(
        appearance.panel_style(),
        WIDE_CONTENT_WIDTH,
        Button::with_style(Target("fixture.header"), appearance.button_style()),
        TrailingCell {
            rect: Rect::new_empty(),
        },
        || TableViewportColors {
            fill: Color::TRANSPARENT,
            border: Color::TRANSPARENT,
        },
    );
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(SCROLLED_VIEWPORT_SIZE.0, SCROLLED_VIEWPORT_SIZE.1);
    panel.layout(&fonts, bounds).unwrap();

    panel.request_scroll_to_focus();
    assert!(panel.flush_pending_scroll_to_focus());
    panel.layout(&fonts, bounds).unwrap();

    let track = panel
        .scrollbar(Direction::Vertical)
        .map(|bar| bar.track_rect)
        .expect("the rows overflow vertically");
    let cell = panel.body.focused_rect().expect("the cell keeps focus");
    assert_eq!(track.left - cell.right, panel.style.scrollbar_margin);
    assert!(panel.contains_viewport_cursor(Point::new(cell.right - 1.0, cell.center_y())));
    assert!(!panel.contains_viewport_cursor(Point::new(cell.right + 1.0, cell.center_y())));
    assert!(cell.left >= panel.content_rect.left);
}

#[test]
fn reveals_show_a_span_once_and_align_a_span_too_long_to_show_at_its_start() {
    let visible = (0.0, 504.0);

    // Already visible: no scrolling.
    assert_eq!(reveal_delta((10.0, 100.0), visible), 0.0);
    // Cut off at either end: just far enough.
    assert_eq!(reveal_delta((-20.0, 50.0), visible), -20.0);
    assert_eq!(reveal_delta((450.0, 520.0), visible), 16.0);

    // A 510-point name field in 504 points of room beside the scrollbar:
    // aligned at its start, and a second reveal leaves it there instead of
    // moving it back and forth.
    let field = (52.0, 562.0);
    let delta = reveal_delta(field, visible);
    assert_eq!(delta, 52.0);
    assert_eq!(
        reveal_delta((field.0 - delta, field.1 - delta), visible),
        0.0
    );
}
