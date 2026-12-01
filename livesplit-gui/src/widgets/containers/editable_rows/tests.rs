//! Windowless row navigation and interaction outcomes with ragged cell counts.
//!
//! Probe widgets expose focus and hover only. No run model, native window,
//! synthetic platform key event, popup or GPU participates in these contracts.

use crate::{
    AccessibilityBuilder, ClickSettings, Window,
    accesskit::{Action, Role, TreeId},
    graphics::{Color, text::FontMgr},
    theme::Appearance,
    widgets::{Row, TableViewport, TableViewportColors, TextBlock, containers::editable_rows::*},
};
use std::{cell::Cell, mem, rc::Rc};

// Logical pixels, matching the fixed-height rows used by the fixture's layout.
const ROW_HEIGHT: f32 = 30.0;

struct CellWidget {
    focused: bool,
}

impl Widget<usize> for CellWidget {
    fn handle_event(&mut self, _event: Event<'_>) -> Update<usize> {
        Update::none()
    }

    fn handle_accessibility_action(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> Update<usize> {
        // Some accessible subcontrols focus their owner when activated.
        Update::redraw_if(path.is_empty() && request.action == Action::Click && self.focus_first())
    }

    fn has_focus(&self) -> bool {
        self.focused
    }

    fn clear_focus(&mut self) -> bool {
        mem::take(&mut self.focused)
    }

    fn focus_first(&mut self) -> bool {
        !mem::replace(&mut self.focused, true)
    }

    fn focus_last(&mut self) -> bool {
        self.focus_first()
    }

    fn measure(&mut self, _fonts: &FontContext, width: f32) -> GuiResult<Measure> {
        Ok(Measure {
            width,
            height: ROW_HEIGHT,
        })
    }
}

#[derive(Clone, Default)]
struct Interaction {
    hovered: Rc<Cell<Option<usize>>>,
    focused: Rc<Cell<Option<usize>>>,
}

impl TableBodyInteraction<usize> for Interaction {
    fn hovered_row_changed(&self, row: Option<usize>) {
        self.hovered.set(row);
    }

    fn row_focused(&self, row: usize) {
        self.focused.set(Some(row));
    }

    fn select_row(&self, row: usize) -> usize {
        row
    }
}

#[track_caller]
fn row(count: usize) -> EditableTableRow<usize> {
    let mut widget = Row::new();
    let mut cells = Vec::new();

    for _ in 0..count {
        let cell = SlotHandle::new(CellWidget { focused: false });
        widget = widget.push(Slot::new(cell.clone()));
        cells.push(cell);
    }

    EditableTableRow::new(SlotHandle::new(widget), cells)
        .expect("the row fixture supplies at least one cell")
}

#[test]
fn interpreted_vertical_navigation_selects_the_row_and_preserves_the_column() {
    let mut body =
        EditableTableBody::new(ROW_HEIGHT, [row(3), row(1), row(2)], Interaction::default());
    assert!(body.cell_handles[0][2].focus_first());

    for (movement, row) in [
        (Movement::DownOrEnd, 1),
        (Movement::DownOrEnd, 2),
        (Movement::UpOrStart, 1),
    ] {
        assert_eq!(
            body.handle_event(Event::Edit {
                command: EditCommand::Move {
                    movement,
                    extend: false
                },
                repeat: false,
                kill_buffer: &Default::default(),
                viewport: None,
            })
            .message,
            Some(row)
        );

        assert_eq!(body.focused_cell(), Some((row, 0)));
    }
}

#[test]
fn label_clicks_follow_editable_rows_across_the_fixed_header() {
    let appearance = Appearance::Dark;
    let header = SlotHandle::new(CellWidget { focused: false });
    let interaction = Interaction::default();
    let captions = ["fixture.first", "fixture.middle", "fixture.last"];
    let cells = captions.map(|_| SlotHandle::new(CellWidget { focused: false }));
    let rows = captions.into_iter().zip(&cells).map(|(caption, cell)| {
        let row = Row::new()
            .push(TextBlock::label(caption, appearance.body_text_style()))
            .push(Slot::new(cell.clone()));
        EditableTableRow::new(SlotHandle::new(row), vec![cell.clone()]).unwrap()
    });
    let panel = TableViewport::new(
        appearance.panel_style(),
        320.0,
        Slot::new(header.clone()),
        EditableTableBody::new(ROW_HEIGHT, rows, interaction.clone()),
        || TableViewportColors {
            fill: Color::TRANSPARENT,
            border: Color::TRANSPARENT,
        },
    );
    let mut root = Column::new().push(panel);
    let bounds = Rect::from_wh(320.0, 240.0);
    root.layout(&FontContext::new(FontMgr::new()), bounds)
        .unwrap();
    let mut builder = AccessibilityBuilder::new("", bounds);
    let mut nodes = Vec::new();
    root.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let (tree, _) = builder.finish(nodes).into_parts();
    let window = Window::for_widget_test();

    for (row, backwards, expected) in [(1, false, Some(1)), (1, true, Some(0)), (0, true, None)] {
        let label = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::TextRun && node.value() == Some(captions[row]))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        let point = Point::new(
            ((label.x0 + label.x1) / 2.0) as f32,
            ((label.y0 + label.y1) / 2.0) as f32,
        );
        for state in [ElementState::Pressed, ElementState::Released] {
            root.handle_event(Event::MouseInput {
                state,
                button: MouseButton::Left,
                position: Some(point),
                window: &window,
                click_settings: ClickSettings::SINGLE,
            });
        }
        assert!(!root.has_focus());
        interaction.focused.set(None);
        root.handle_event(Event::Edit {
            command: EditCommand::NextField { backwards },
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        });
        assert_eq!(cells.iter().position(SlotHandle::has_focus), expected);
        assert_eq!(interaction.focused.get(), expected);
        assert_eq!(header.has_focus(), expected.is_none());
    }
}

#[test]
fn vertical_navigation_clamps_to_short_rows_without_wrapping_at_edges() {
    let mut body =
        EditableTableBody::new(ROW_HEIGHT, [row(3), row(1), row(2)], Interaction::default());
    assert!(body.cell_handles[0][2].focus_first());
    assert_eq!(body.move_focus_vertical(false), Some(1));
    assert_eq!(body.focused_cell(), Some((1, 0)));
    assert!(!body.cell_handles[0][2].has_focus());
    assert_eq!(body.move_focus_vertical(false), Some(2));
    assert_eq!(body.focused_cell(), Some((2, 0)));
    assert_eq!(body.move_focus_vertical(false), None);
    assert_eq!(body.focused_cell(), Some((2, 0)));
    assert_eq!(body.move_focus_vertical(true), Some(1));
    assert_eq!(body.move_focus_vertical(true), Some(0));
    assert_eq!(body.move_focus_vertical(true), None);
    assert_eq!(body.focused_cell(), Some((0, 0)));
}

#[test]
fn accessible_actions_report_only_focus_entering_a_different_row() {
    let interaction = Interaction::default();
    let mut body = EditableTableBody::new(ROW_HEIGHT, [row(1), row(2)], interaction.clone());
    assert!(body.focus_first());
    assert_eq!(interaction.focused.take(), Some(0));

    for (path, action, expected_row) in [
        (&[1, 0][..], Action::SetValue, None),
        (&[1, 9], Action::Click, None),
        (&[1, 0], Action::Click, Some(1)),
        (&[1, 1], Action::Click, None),
    ] {
        body.handle_accessibility_action(
            path,
            &ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: NodeId(0),
                data: None,
            },
        );
        assert_eq!(interaction.focused.take(), expected_row);
    }
    assert_eq!(body.focused_cell(), Some((1, 1)));
}

#[test]
fn focus_and_hover_report_row_positions_without_consuming_idle_frames() {
    let interaction = Interaction::default();
    let mut body = EditableTableBody::new(ROW_HEIGHT, [row(2), row(1)], interaction.clone());
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_xywh(10.0, 20.0, 200.0, ROW_HEIGHT * 2.0);
    body.layout(&fonts, bounds).expect("the CPU table lays out");
    assert!(body.focus_first());
    assert_eq!(interaction.focused.get(), Some(0));
    assert!(body.advance_focus_within(false));
    assert_eq!(interaction.focused.get(), Some(0));
    assert!(body.advance_focus_within(false));
    assert_eq!(interaction.focused.get(), Some(1));

    for (position, expected) in [
        (Point::new(20.0, 25.0), Some(0)),
        (Point::new(20.0, 55.0), Some(1)),
        (Point::new(bounds.right, 55.0), None),
        (Point::new(20.0, bounds.bottom), None),
    ] {
        body.handle_event(Event::PointerPosition { position });
        assert_eq!(interaction.hovered.get(), expected);
    }

    body.handle_event(Event::CursorLeft);
    assert_eq!(interaction.hovered.get(), None);
    assert_eq!(body.frame_request(), FrameRequest::default());
    assert!(body.clear_focus());
    assert!(body.focus_last());
    assert_eq!(interaction.focused.get(), Some(1));
}

#[test]
fn empty_tables_are_inert_and_empty_cell_rows_are_rejected() {
    assert!(EditableTableRow::new(SlotHandle::new(Row::<usize>::new()), Vec::new()).is_none());
    let mut body = EditableTableBody::new(ROW_HEIGHT, [], Interaction::default());
    assert!(!body.focus_first());
    assert!(!body.focus_last());
    assert_eq!(body.move_focus_vertical(false), None);
    assert_eq!(body.frame_request(), FrameRequest::default());
}

#[test]
fn captured_rows_keep_their_press_across_passive_cursor_leave_and_receive_clips() {
    struct CaptureCell {
        capture: Rc<Cell<bool>>,
        viewport: Rc<Cell<Rect>>,
    }

    impl Widget<usize> for CaptureCell {
        fn handle_event(&mut self, _: Event<'_>) -> Update<usize> {
            Update::none()
        }

        fn set_viewport(&mut self, viewport: Rect) {
            self.viewport.set(viewport);
        }

        fn captures_pointer(&self) -> bool {
            self.capture.get()
        }
    }

    let capture = Rc::new(Cell::new(true));
    let viewport = Rc::new(Cell::new(Rect::new_empty()));
    let cell = SlotHandle::new(CaptureCell {
        capture: capture.clone(),
        viewport: viewport.clone(),
    });
    let row = EditableTableRow::new(cell.clone(), vec![cell]).unwrap();
    let mut body = EditableTableBody::new(ROW_HEIGHT, [row], Interaction::default());
    // The press establishes this row before its child starts capture. No native
    // window is needed to exercise the subsequent passive refresh/leave path.
    body.pressed_row = Some(0);
    let clip = Rect::from_wh(100.0, ROW_HEIGHT);
    body.set_viewport(clip);
    body.handle_event(Event::CursorLeft);

    assert_eq!(viewport.get(), clip);
    assert!(body.captures_pointer());
    assert_eq!(body.pressed_row, Some(0));

    capture.set(false);
    body.handle_event(Event::CursorLeft);
    assert!(!body.captures_pointer());
    assert_eq!(body.pressed_row, None);
}
