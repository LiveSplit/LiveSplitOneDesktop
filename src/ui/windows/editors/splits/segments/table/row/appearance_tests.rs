//! CPU row paint and retained interaction state with explicit owner publishers.
//!
//! Fixtures use real core snapshots and input models, without native events or
//! global preferences. Reference paint isolates the row background from its
//! unchanged child controls; the caller lays out each retained row only once.

use crate::{
    localization::LiveLanguage,
    ui::{
        editor_controls::EditorControls,
        windows::editors::splits::{
            segments::{
                EditorRowTarget, SegmentCellChrome, SegmentCommand, SelectedSegmentHandle,
                segment_row_input_handles_from_values,
                selection::RunEditorStateExt,
                table::{
                    SegmentRowControls, SegmentsTableRowData, TableRowInputs,
                    appearance_tests::{assert_color, draw, layout, rasterize},
                    row::SegmentsTableRowWidget,
                },
            },
            shell::action::SplitsEditorCommand,
        },
    },
};
use livesplit_core::{
    Lang, Run, RunEditor, Segment, run::editor::SelectionState, settings::ImageCache,
};
use livesplit_gui::{
    FontContext, PopupSourceId,
    drawing::draw_vertical_gradient_rect,
    graphics::{Color, Paint, Point, Rect, text::FontMgr},
    input::{ElementState, ModifiersState},
    theme::{Appearance, AppearanceHandle, LiveAppearance},
    widgets::{
        Card, Event, Flexible, Insets, PopupMenuHandle, Row, Spacer, TextInputHandle, Widget,
    },
};
use std::{cell::RefCell, rc::Rc};

// Minimum columns plus one comparison, at the 30px row height.
const BOUNDS: Rect = Rect {
    left: 0.0,
    top: 0.0,
    right: 682.0,
    bottom: 30.0,
};

#[track_caller]
fn row(reader: AppearanceHandle) -> (SegmentsTableRowWidget, TextInputHandle<SegmentCellChrome>) {
    let mut run = Run::new();
    run.push_segment(Segment::new("start"));
    run.push_segment(Segment::new("editable segment"));
    let editor = RunEditor::new(run).expect("two segments form a valid run");
    let state = editor.state(&mut ImageCache::new(), Lang::Japanese);
    let segment = state.segments().nth(1).expect("the second segment exists");
    let selected = SelectedSegmentHandle::default();
    let inputs = segment_row_input_handles_from_values(segment, selected.clone(), &reader);
    let name = inputs.name.clone();

    let (row, _) = SegmentsTableRowWidget::new(
        SegmentsTableRowData {
            target: EditorRowTarget::Segment(1),
            is_indented: true,
            starts_new_section: false,
            has_explicit_icon: true,
            icon: None,
        },
        1,
        selected,
        TableRowInputs::Segment(inputs),
        SegmentRowControls {
            controls: EditorControls::for_tests(),
            menu: PopupMenuHandle::new(Vec::new()),
            source: PopupSourceId::new(),
            row: Rc::new(RefCell::new(None)),
        },
        LiveLanguage::new(Lang::Japanese).reader(),
        reader,
    );

    (row, name)
}

#[test]
fn row_background_priority_gradients_and_dividers_follow_the_live_owner() {
    let fonts = FontContext::new(FontMgr::new());

    for captured in [Appearance::Dark, Appearance::Light] {
        let mut owner = LiveAppearance::new(captured);
        let (mut row, _) = row(owner.reader());
        layout(&mut row, &fonts, BOUNDS);

        for appearance in [Appearance::Dark, Appearance::Light, captured] {
            owner.set(appearance);

            for selection in [
                SelectionState::NotSelected,
                SelectionState::Selected,
                SelectionState::Active,
            ] {
                row.selected_segment
                    .set_states(vec![SelectionState::NotSelected, selection.clone()]);

                for (hovered, even, section) in [
                    (false, false, false),
                    (false, true, false),
                    (true, false, false),
                    (true, true, false),
                    (false, false, true),
                    (false, true, true),
                    (true, false, true),
                    (true, true, true),
                ] {
                    row.hovered = hovered;
                    row.row_index = usize::from(!even);
                    row.row.starts_new_section = section;

                    // The four backgrounds define priority independently
                    // of parity/section; active and selected share one gradient.
                    let (top, bottom) = match (selection.is_selected_or_active(), hovered, even) {
                        (true, true, _) => (
                            appearance.selected_row_hover_top_color(),
                            appearance.selected_row_hover_bottom_color(),
                        ),
                        (true, false, _) => (
                            appearance.selected_row_top_color(),
                            appearance.selected_row_bottom_color(),
                        ),
                        (false, true, _) => (appearance.hover_row_color(), Color::TRANSPARENT),
                        (false, false, true) => (appearance.light_row_color(), Color::TRANSPARENT),
                        (false, false, false) => (appearance.dark_row_color(), Color::TRANSPARENT),
                    };

                    let reference = rasterize(|canvas| {
                        if selection.is_selected_or_active() {
                            draw_vertical_gradient_rect(canvas, BOUNDS, top, bottom);
                        } else {
                            let mut paint = Paint::default();
                            paint.set_anti_alias(true);
                            paint.set_color(top);
                            canvas.draw_rect(BOUNDS, &paint);
                        }

                        if section {
                            let mut paint = Paint::default();
                            // Divider alpha on the 0..255 opacity scale.
                            paint.set_color(appearance.text_color().with_a(70));
                            canvas.draw_line((0.0, 0.0), (682.0, 0.0), &paint);
                        }

                        row.content
                            .draw(canvas, &fonts, false)
                            .expect("the unchanged cells draw");
                    });
                    assert_eq!(draw(&mut row, &fonts), reference);
                    assert_eq!(row.rect, BOUNDS);
                }
            }
        }
    }
}

#[test]
fn horizontally_panned_cells_leave_the_scrollbar_lane_to_the_row_background() {
    let fonts = FontContext::new(FontMgr::new());
    let appearance = Appearance::Dark;
    let (mut row, _) = row(LiveAppearance::new(appearance).reader());
    // Solid ink stands in for a wide field. A glyph-based probe would depend
    // on font metrics and whether the text backend uses a native field.
    let mut cell = appearance.dialog_footer_style();
    cell.fill = Color::MAGENTA;
    cell.padding = Insets::default();
    row.content = Row::new()
        .push(Flexible::new(Card::with_style(Spacer::new(BOUNDS.height()), cell)).grow(1.0));
    layout(&mut row, &fonts, BOUNDS);
    let visible = Rect::from_wh(BOUNDS.width() / 2.0, BOUNDS.height());
    row.set_viewport(visible);
    let pixels = draw(&mut row, &fonts);
    let x = visible.right as usize;
    let y = visible.center_y() as usize;
    assert_color(&pixels, (x - 1, y), Color::MAGENTA);
    assert_color(&pixels, (x, y), appearance.dark_row_color());
    assert_color(&pixels, (x + 16, y), appearance.dark_row_color());
}

#[test]
fn a_row_is_selected_on_press_and_a_release_never_selects_a_row() {
    let fonts = FontContext::new(FontMgr::new());
    let (mut row, _) = row(LiveAppearance::new(Appearance::Dark).reader());
    layout(&mut row, &fonts, BOUNDS);
    let cell = BOUNDS.center();
    row.handle_event(Event::PointerPosition { position: cell });
    assert!(matches!(
        row.primary_selection(ElementState::Pressed),
        Some(SplitsEditorCommand::Segments(
            SegmentCommand::SelectSegment(1)
        ))
    ));
    row.handle_event(Event::CursorLeft);
    assert!(row.primary_selection(ElementState::Released).is_none());
    row.handle_event(Event::PointerPosition { position: cell });
    assert!(row.primary_selection(ElementState::Released).is_none());

    // The icon has its own menu and must not also select the entire row.
    row.handle_event(Event::PointerPosition {
        position: Point::new(BOUNDS.left, cell.y),
    });
    assert!(row.primary_selection(ElementState::Pressed).is_none());
}

#[test]
fn publication_preserves_row_gestures_focus_drafts_and_independent_owner_lifetimes() {
    let fonts = FontContext::new(FontMgr::new());
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let other = LiveAppearance::new(Appearance::Light);
    let (mut row, name) = row(owner.reader());
    let (mut independent, _) = self::row(other.reader());
    layout(&mut row, &fonts, BOUNDS);
    layout(&mut independent, &fonts, BOUNDS);
    let independent_pixels = draw(&mut independent, &fonts);
    assert!(row.focus_first());
    name.with_field_mut(|field| {
        field.input.set_text_and_reset_history(String::new());
        field.input.insert_text("uncommitted draft");
        field.input.set_selection(2, 6);
        *field.data.pending_value.borrow_mut() = Some("queued value".into());
    });
    let position = Point::new(100.0, 15.0);
    let update = row.handle_event(Event::PointerPosition { position });
    assert!(update.message.is_none());
    let update = row.handle_event(Event::ModifiersChanged(ModifiersState::SHIFT));
    assert!(update.message.is_none());
    let focus = row.focused_rect();
    let frame = row.frame_request();
    let dark = draw(&mut row, &fonts);
    owner.set(Appearance::Light);
    let light = draw(&mut row, &fonts);
    assert_ne!(dark, light);
    owner.set(Appearance::Dark);
    assert_eq!(draw(&mut row, &fonts), dark);
    owner.set(Appearance::Light);
    drop(owner);
    drop(other);
    assert_eq!(draw(&mut row, &fonts), light);
    assert_eq!(draw(&mut independent, &fonts), independent_pixels);
    assert!(row.hovered && row.has_focus());
    assert_eq!(row.rect, BOUNDS);
    assert_eq!(row.cursor_position, position);
    assert_eq!(row.modifiers, ModifiersState::SHIFT);
    assert_eq!(row.focused_rect(), focus);
    assert_eq!(row.frame_request(), frame);
    assert!(matches!(
        row.selection_action(),
        SplitsEditorCommand::Segments(SegmentCommand::SelectSegmentRange(1))
    ));
    name.with_field_mut(|field| {
        assert_eq!(field.input.text(), "uncommitted draft");
        assert_eq!(field.input.selected_text().as_deref(), Some("comm"));

        assert_eq!(
            field.data.pending_value.borrow().as_deref(),
            Some("queued value")
        );

        // The model's undo history belongs to the portable editing engine; macOS
        // edits text natively (`livesplit_gui::text_input::NATIVE_EDITING`).
        #[cfg(not(target_os = "macos"))]
        {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "");
        }
    });
}
