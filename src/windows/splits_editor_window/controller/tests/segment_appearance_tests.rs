//! Retained segment/group input palettes, live highlights and editing-state reuse.
//!
//! The parent supplies real CPU editors with explicit owner readers. Native input
//! and persistence remain outside these cases; local publishers and fonts must
//! not change process preferences or trigger editor commits. Table paint coverage
//! follows core presentation rows independently of semantic segment/group identity.

use crate::windows::splits_editor_window::util::RunEditorStateExt;
use livesplit_gui::WindowPresentation;

use crate::{
    localization::LiveLanguage,
    windows::splits_editor_window::{
        SplitsEditorWindow,
        action::{SplitsEditorAction, SplitsEditorCommand},
        controller::tests::{
            shell_appearance_tests::{paint, tree},
            window_with_appearance, window_with_appearance_reader,
        },
        layout::FixedSize,
        segments::{SegmentCellChrome, SegmentCellKind, SegmentCommand},
    },
};
use livesplit_core::{
    Lang, TimeSpan,
    run::editor::{RowState as RunEditorRow, SelectionState},
};
use livesplit_gui::{
    FontContext,
    skia_safe::{Color, FontMgr},
    text_input::{TextInput, TextInputStyle},
    theme::{Appearance, FONT_SIZE_CONTROL, FONT_SIZE_HIDDEN, LiveAppearance},
    widgets::{Row, TextInputChrome, TextInputHandle, TextInputWidget, Widget, WidgetSlot},
};

fn cells(editor: &SplitsEditorWindow) -> Vec<TextInputHandle<SegmentCellChrome>> {
    let mut cells = editor.segments.group_names.clone();
    for row in &editor.segments.segment_rows {
        cells.extend([
            row.name.clone(),
            row.split_time.clone(),
            row.segment_time.clone(),
            row.best_segment_time.clone(),
        ]);
        cells.extend(row.comparison_times.iter().cloned());
    }
    cells
}

fn group(editor: &mut SplitsEditorWindow) {
    editor.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::SelectSegment(1),
    ));
    editor.handle_action(SplitsEditorCommand::Segments(
        SegmentCommand::SelectSegmentRange(2),
    ));
    editor.handle_action(SplitsEditorCommand::Segments(SegmentCommand::CreateGroup));
    assert_eq!(editor.segments.group_names.len(), 1);
}

#[test]
fn assembled_segment_and_group_rows_observe_their_owner_without_rebuilding_inputs() {
    use crate::windows::splits_editor_window::controller::tests::shell_appearance_tests::{
        PIXEL_BYTES, WIDTH, paint_slot,
    };
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let other = LiveAppearance::new(Appearance::Light);
    let mut editor = window_with_appearance_reader(&language, owner.reader());
    let mut independent = window_with_appearance_reader(&language, other.reader());
    group(&mut editor);
    group(&mut independent);
    paint(&mut editor.shell.root, &fonts);
    paint(&mut independent.shell.root, &fonts);
    let independent_pixels = paint_slot(&independent.shell.editor_panel, &fonts);
    let name = editor.segments.segment_rows[1].name.clone();
    name.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text("retained draft");
        field.input.set_selection(0, 8);
    });
    let slot = WidgetSlot::new(editor.shell.editor_panel.clone());
    let before_tree = tree(&slot).into_parts().0;
    let bounds = |state: &livesplit_gui::accesskit::TreeUpdate| {
        state
            .nodes
            .iter()
            .filter_map(|(_, node)| node.bounds())
            .collect::<Vec<_>>()
    };
    let mut rows: Vec<_> = before_tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == livesplit_gui::accesskit::Role::TextInput)
        .map(|(_, node)| {
            let rect = node.bounds().expect("table inputs expose bounds");
            (rect.y0 + rect.y1) / 2.0
        })
        .collect();
    rows.sort_by(f64::total_cmp);
    rows.dedup();
    let state = editor.editor_state();
    assert_eq!(rows.len(), state.rows.len());
    assert_eq!(rows.len(), 5);
    let selected: Vec<_> = state
        .rows
        .iter()
        .map(|row| match row {
            RunEditorRow::Segment(segment) => segment.selected.is_selected_or_active(),
            RunEditorRow::SegmentGroup(group) => group.selected,
        })
        .collect();
    assert_eq!(selected, [false, true, true, true, false]);
    // The mounted table follows the editor's action rail. Derive its icon
    // interior from actual input bounds: the 52px icon cell, inset 10px.
    let column = before_tree
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == livesplit_gui::accesskit::Role::TextInput)
        .map(|(_, node)| node.bounds().expect("table inputs expose bounds").x0)
        .min_by(f64::total_cmp)
        .expect("the table contains inputs")
        - 52.0
        + 10.0;
    let samples = |pixels: &[u8]| -> Vec<[u8; PIXEL_BYTES]> {
        rows.iter()
            .map(|&center| {
                // Blank icon interior, away from text, dividers and viewport borders.
                let offset = (center as usize * WIDTH as usize + column as usize) * PIXEL_BYTES;
                pixels[offset..offset + PIXEL_BYTES]
                    .try_into()
                    .expect("one RGBA pixel")
            })
            .collect()
    };
    let dark = paint_slot(&editor.shell.editor_panel, &fonts);
    let dark_samples = samples(&dark);
    for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
        owner.set(appearance);
        let pixels = paint_slot(&editor.shell.editor_panel, &fonts);
        for (index, sample) in samples(&pixels).iter().enumerate() {
            if !selected[index] {
                let color = if index % 2 == 0 {
                    appearance.light_row_color()
                } else {
                    appearance.dark_row_color()
                };
                assert_eq!(*sample, [color.r(), color.g(), color.b(), color.a()]);
            }
            if appearance == Appearance::Light {
                assert_ne!(
                    *sample, dark_samples[index],
                    "every mounted row observes its reader"
                );
            } else {
                assert_eq!(*sample, dark_samples[index]);
            }
        }
        assert_eq!(bounds(&tree(&slot).into_parts().0), bounds(&before_tree));
        assert_eq!(
            paint_slot(&independent.shell.editor_panel, &fonts),
            independent_pixels
        );
        name.with_field_mut(|field| {
            assert_eq!(field.input.text(), "retained draft");
            assert_eq!(field.input.selected_text().as_deref(), Some("retained"));
            assert_eq!(field.data.stored_value.borrow().as_str(), "Subsplit A");
            assert!(field.data.pending_value.borrow().is_none());
        });
    }
    // Publication remains paint-only even after publishers disappear. A normal
    // view refresh still uses the originating reader and retains the draft model.
    let retained = paint_slot(&editor.shell.editor_panel, &fonts);
    drop(owner);
    drop(other);
    assert_eq!(paint_slot(&editor.shell.editor_panel, &fonts), retained);
    editor.theme_changed();
    paint(&mut editor.shell.root, &fonts);
    assert_eq!(
        samples(&paint_slot(&editor.shell.editor_panel, &fonts)),
        samples(&retained)
    );
    assert_eq!(
        editor.segments.segment_rows[1].name.text(),
        "retained draft"
    );
    assert_eq!(editor.editor.run().segment(1).name(), "Subsplit A");
    assert_eq!(
        paint_slot(&independent.shell.editor_panel, &fonts),
        independent_pixels
    );
}

fn reference_style(kind: SegmentCellKind, captured: Appearance) -> TextInputStyle {
    let mut style = captured.text_input_style(FONT_SIZE_CONTROL);
    // Expected compact, borderless cell metrics, in logical pixels. Selection
    // and best-time overrides are applied separately from this captured base.
    style.label_font_size = FONT_SIZE_HIDDEN;
    style.padding_x = 8.0;
    style.padding_y = 4.0;
    style.border_radius = 0.0;
    style.border_width = 0.0;
    style.focused_border_width = 0.0;
    style.colors.fill = Color::TRANSPARENT;
    style.colors.border = Color::TRANSPARENT;
    style.colors.focused_border = Color::TRANSPARENT;
    style.colors.invalid_border = Color::TRANSPARENT;
    style.single_line_text_align =
        if matches!(kind, SegmentCellKind::Name | SegmentCellKind::GroupName) {
            livesplit_gui::text_input::TextInputSingleLineAlign::Start
        } else {
            livesplit_gui::text_input::TextInputSingleLineAlign::End
        };
    style
}

fn assert_style(actual: &TextInputStyle, expected: &TextInputStyle) {
    let metrics = |s: &TextInputStyle| {
        [
            s.label_font_size,
            s.text_font_size,
            s.padding_x,
            s.padding_y,
            s.border_radius,
            s.border_width,
            s.focused_border_width,
            s.line_height_factor,
            s.caret_width,
            s.single_line_layout_width,
            s.single_line_scroll_padding,
            s.trailing_text_gap,
        ]
    };
    let colors = |s: &TextInputStyle| {
        let c = s.colors;
        [
            c.fill,
            c.border,
            c.focused_border,
            c.invalid_border,
            c.label,
            c.text,
            c.invalid_text,
            c.placeholder,
            c.selection,
            c.unfocused_selection,
            c.preedit_text,
            c.preedit_background,
        ]
    };
    assert_eq!(metrics(actual), metrics(expected));
    assert_eq!(colors(actual), colors(expected));
    assert_eq!(actual.font_families, expected.font_families);
    assert!(actual.single_line_text_align == expected.single_line_text_align);
    assert_eq!(
        actual.reserve_trailing_text_space,
        expected.reserve_trailing_text_space
    );
    assert_eq!(actual.invalid, expected.invalid);
}

fn assert_bases(editor: &SplitsEditorWindow, captured: Appearance) {
    for cell in cells(editor) {
        cell.with_field_mut(|field| {
            assert_style(
                &field.data.style,
                &reference_style(field.data.kind, captured),
            )
        });
    }
}

#[derive(Clone)]
struct ReferenceChrome(TextInputStyle);

impl TextInputChrome for ReferenceChrome {
    fn label(&self) -> &str {
        ""
    }
    fn placeholder(&self) -> &str {
        ""
    }
    fn style(&self, _input: &TextInput) -> TextInputStyle {
        self.0.clone()
    }
}

#[test]
fn segment_chrome_keeps_base_styles_while_selection_highlight_and_invalid_paint_stay_live() {
    let fonts = FontContext::new(FontMgr::new());
    let language = LiveLanguage::new(Lang::Japanese);
    for captured in [Appearance::Dark, Appearance::Light] {
        let mut owner = LiveAppearance::new(captured);
        let mut editor = window_with_appearance_reader(&language, owner.reader());
        editor
            .editor
            .add_comparison("fixture.comparison")
            .expect("the unique comparison can be added");
        // Distinct split, derived segment, best and comparison times ensure the
        // borrowed row snapshot cannot accidentally swap interchangeable strings.
        // These fixture times are seconds, with best times below segment times.
        for (index, split, best, comparison) in [(0, 12.5, 10.0, 15.0), (1, 30.0, 13.0, 35.0)] {
            editor.editor.select_only(index);
            let mut segment = editor.editor.active_segment();
            segment.set_split_time(Some(TimeSpan::from_seconds(split)));
            segment.set_best_segment_time(Some(TimeSpan::from_seconds(best)));
            segment.set_comparison_time(
                "fixture.comparison",
                Some(TimeSpan::from_seconds(comparison)),
            );
        }
        editor.rebuild_root();
        group(&mut editor);
        let independent = window_with_appearance(&language, captured);
        assert_bases(&editor, captured);
        let initial = editor.editor_state();
        for (row, segment) in editor.segments.segment_rows.iter().zip(initial.segments()) {
            let values = [
                (&row.name, SegmentCellKind::Name, segment.name.as_str()),
                (
                    &row.split_time,
                    SegmentCellKind::SplitTime,
                    segment.split_time.as_str(),
                ),
                (
                    &row.segment_time,
                    SegmentCellKind::SegmentTime,
                    segment.segment_time.as_str(),
                ),
                (
                    &row.best_segment_time,
                    SegmentCellKind::BestSegmentTime,
                    segment.best_segment_time.as_str(),
                ),
            ];
            for (model, kind, text) in values.into_iter().chain(
                row.comparison_times
                    .iter()
                    .zip(&segment.comparison_times)
                    .enumerate()
                    .map(|(index, (model, text))| {
                        (model, SegmentCellKind::ComparisonTime(index), text.as_str())
                    }),
            ) {
                model.with_field_mut(|field| {
                    assert!(field.data.kind == kind);
                    assert_eq!(field.data.row_index, segment.segment_index);
                    assert_eq!(field.input.text(), text);
                    assert_eq!(field.data.stored_value.borrow().as_str(), text);
                    assert!(field.data.pending_value.borrow().is_none());
                    assert!(!field.data.invalid);
                    assert_eq!(
                        field.data.highlight_as_best_segment,
                        kind == SegmentCellKind::SegmentTime
                            && segment.segment_time == segment.best_segment_time
                    );
                });
            }
        }
        for appearance in [Appearance::Dark, Appearance::Light, Appearance::Dark] {
            owner.set(appearance);
            for selected in [false, true] {
                editor.editor.select_only(if selected { 1 } else { 0 });
                if selected {
                    editor.editor.select_range(2);
                }
                let state = editor.editor_state();
                editor
                    .segments_edit()
                    .sync_selection_state_from_editor(&state);
                for handle in cells(&editor) {
                    handle.with_field_mut(|field| {
                        let selected = if field.data.kind == SegmentCellKind::GroupName {
                            selected
                        } else {
                            editor
                                .segments
                                .selected_segment
                                .selection_state(field.data.row_index)
                                .is_selected_or_active()
                        };
                        for highlight in [false, true] {
                            for invalid in [false, true] {
                                field.data.highlight_as_best_segment = highlight;
                                field.data.invalid = invalid;
                                let mut expected = reference_style(field.data.kind, captured);
                                expected.invalid = invalid;
                                if selected {
                                    expected.colors.text = Color::WHITE;
                                }
                                if highlight {
                                    expected.colors.text = if selected {
                                        appearance.best_segment_selected_color()
                                    } else {
                                        appearance.best_segment_color()
                                    };
                                }
                                assert_style(&field.data.style(&field.input), &expected);
                            }
                        }
                    });
                }
            }
            assert_bases(&independent, captured);
        }

        // A retained controller paints the independently assembled expected
        // input style, including invalid/selection chrome and exact cell bounds.
        // The time cell is 110 by 30 logical pixels; the row lays it out.
        let model = editor.segments.segment_rows[1].segment_time.clone();
        let mut actual: Row<SplitsEditorAction> = Row::new().push(FixedSize::new(
            TextInputWidget::new(
                model.clone(),
                &livesplit_gui::PopupCommandQueue::new().producer(),
            ),
            110.0,
            30.0,
        ));
        assert!(actual.focus_first());
        model.with_field_mut(|field| {
            field.input.set_text_and_reset_history("12.5".into());
            field.input.set_selection(0, 2);
            field.data.highlight_as_best_segment = true;
        });
        for selected in [false, true] {
            editor.segments.selected_segment.set_states(vec![
                SelectionState::NotSelected,
                if selected {
                    SelectionState::Selected
                } else {
                    SelectionState::NotSelected
                },
            ]);
            for appearance in [Appearance::Dark, Appearance::Light] {
                owner.set(appearance);
                for invalid in [false, true] {
                    model.with_field_mut(|field| field.data.invalid = invalid);
                    let mut style = reference_style(SegmentCellKind::SegmentTime, captured);
                    style.invalid = invalid;
                    style.colors.text = if selected {
                        appearance.best_segment_selected_color()
                    } else {
                        appearance.best_segment_color()
                    };
                    let reference =
                        TextInputHandle::new(ReferenceChrome(style), "12.5".into(), false);
                    let mut expected: Row<SplitsEditorAction> = Row::new().push(FixedSize::new(
                        TextInputWidget::new(
                            reference.clone(),
                            &livesplit_gui::PopupCommandQueue::new().producer(),
                        ),
                        110.0,
                        30.0,
                    ));
                    assert!(expected.focus_first());
                    reference.with_field_mut(|field| field.input.set_selection(0, 2));
                    assert!(paint(&mut actual, &fonts) == paint(&mut expected, &fonts));
                    let bounds = |root: &Row<SplitsEditorAction>| {
                        tree(root)
                            .into_parts()
                            .0
                            .nodes
                            .iter()
                            .filter_map(|(_, node)| node.bounds())
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(bounds(&actual), bounds(&expected));
                    assert_eq!(actual.frame_request(), expected.frame_request());
                    assert!(actual.has_focus());
                    assert_eq!(
                        model.with_field_mut(|field| field.input.selected_text()),
                        Some("12".into())
                    );
                }
            }
        }
        let retained = paint(&mut actual, &fonts);
        drop(owner);
        assert!(paint(&mut actual, &fonts) == retained);
    }
}

#[test]
fn segment_and_group_refresh_preserves_drafts_validation_pending_values_and_history() {
    let language = LiveLanguage::new(Lang::Japanese);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut editor = window_with_appearance_reader(&language, owner.reader());
    group(&mut editor);
    let name = editor.segments.segment_rows[0].name.clone();
    let group_name = editor.segments.group_names[0].clone();
    const DRAFT: &str = "é🔒中";
    for model in [&name, &group_name] {
        model.with_field_mut(|field| {
            field.input.select_all();
            field.input.insert_text(DRAFT);
            field.input.set_selection(2, 6);
            field.data.on_blur(&mut field.input);
        });
    }
    let invalid = editor.segments.segment_rows[2].split_time.clone();
    invalid.with_field_mut(|field| {
        field
            .input
            .set_text_and_reset_history("invalid.fixture".into());
        field.data.invalid = true;
    });
    let state = editor.editor_state();
    let selected: Vec<_> = state.segments().map(|row| row.selected.clone()).collect();
    let inherited = group_name.with_field_mut(|field| field.data.placeholder.clone());
    assert!(!inherited.is_empty());
    for appearance in [Appearance::Light, Appearance::Dark, Appearance::Light] {
        owner.set(appearance);
        // Publishing paint data alone must leave the Unicode selection intact.
        // The existing view reconstruction creates controllers that clear text
        // selection; its separate lifecycle issue does not reset model history.
        for model in [&name, &group_name] {
            model.with_field_mut(|field| {
                assert_eq!(field.input.selected_text().as_deref(), Some("🔒"))
            });
        }
        editor.theme_changed();
        assert_bases(&editor, Appearance::Dark);
        assert_eq!(editor.segments.segment_rows[0].name.text(), DRAFT);
        assert_eq!(editor.segments.group_names[0].text(), DRAFT);
        assert_eq!(editor.editor.run().segment(0).name(), "Start");
        assert_eq!(
            editor
                .editor_state()
                .segments()
                .map(|row| row.selected.clone())
                .collect::<Vec<_>>(),
            selected
        );
        assert_eq!(
            group_name.with_field_mut(|field| field.data.placeholder.clone()),
            inherited
        );
        for (model, original) in [(&name, "Start"), (&group_name, "")] {
            model.with_field_mut(|field| {
                assert_eq!(field.data.stored_value.borrow().as_str(), original);
                assert_eq!(field.data.pending_value.borrow().as_deref(), Some(DRAFT));
                assert!(field.input.undo());
                assert_eq!(field.input.text(), original);
                assert!(field.input.redo());
                assert_eq!(field.input.text(), DRAFT);
                field.input.set_selection(2, 6);
            });
        }
        invalid.with_field_mut(|field| {
            assert!(field.data.invalid);
            assert!(field.data.style(&field.input).invalid);
            assert_eq!(field.input.text(), "invalid.fixture");
        });
    }
}

#[test]
fn segment_and_group_models_capture_owner_only_at_existing_creation_and_replacement_guards() {
    let language = LiveLanguage::new(Lang::Japanese);
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let mut other = LiveAppearance::new(Appearance::Light);
    let mut editor = window_with_appearance_reader(&language, owner.reader());
    let independent = window_with_appearance_reader(&language, other.reader());
    assert_bases(&editor, Appearance::Dark);
    assert_bases(&independent, Appearance::Light);
    let retained = editor.segments.segment_rows[0].name.clone();
    owner.set(Appearance::Light);
    editor.editor.select_only(0);
    editor.editor.active_segment().set_name("core.updated");
    let state = editor.editor_state();
    editor
        .segments_edit()
        .sync_segment_inputs_from_editor(&state);
    assert_eq!(retained.text(), "core.updated");
    assert_bases(&editor, Appearance::Dark);
    group(&mut editor);
    // Appending group models captures the current owner without replacing rows.
    assert_style(
        &editor.segments.group_names[0].with_field_mut(|field| field.data.style.clone()),
        &reference_style(SegmentCellKind::GroupName, Appearance::Light),
    );
    for row in &editor.segments.segment_rows {
        row.name.with_field_mut(|field| {
            assert_style(
                &field.data.style,
                &reference_style(SegmentCellKind::Name, Appearance::Dark),
            )
        });
    }
    let group_name = editor.segments.group_names[0].clone();
    editor
        .editor
        .add_comparison("fixture.comparison")
        .expect("the unique comparison can be added");
    let state = editor.editor_state();
    editor
        .segments_edit()
        .sync_segment_inputs_from_editor(&state);
    assert_bases(&editor, Appearance::Light);
    assert_eq!(editor.segments.segment_rows.len(), 4);
    assert!(
        editor
            .segments
            .segment_rows
            .iter()
            .all(|row| row.comparison_times.len() == state.comparison_names.len())
    );
    editor.segments.segment_rows[0]
        .name
        .with_field_mut(|field| {
            field
                .input
                .set_text_and_reset_history("replacement.draft".into())
        });
    assert_eq!(retained.text(), "core.updated");
    owner.set(Appearance::Dark);
    editor.editor.select_only(0);
    editor.editor.insert_segment_below();
    let state = editor.editor_state();
    editor
        .segments_edit()
        .sync_segment_inputs_from_editor(&state);
    assert_eq!(editor.segments.segment_rows.len(), 5);
    for row in &editor.segments.segment_rows {
        row.name.with_field_mut(|field| {
            assert_style(
                &field.data.style,
                &reference_style(SegmentCellKind::Name, Appearance::Dark),
            )
        });
    }
    assert_style(
        &group_name.with_field_mut(|field| field.data.style.clone()),
        &reference_style(SegmentCellKind::GroupName, Appearance::Light),
    );
    drop(owner);
    other.set(Appearance::Dark);
    editor
        .editor
        .add_comparison("retained.owner")
        .expect("the retained reader supports later model creation");
    let state = editor.editor_state();
    editor
        .segments_edit()
        .sync_segment_inputs_from_editor(&state);
    assert_bases(&independent, Appearance::Light);
    for cell in cells(&editor)
        .into_iter()
        .skip(editor.segments.group_names.len())
    {
        cell.with_field_mut(|field| {
            assert_style(
                &field.data.style,
                &reference_style(field.data.kind, Appearance::Dark),
            )
        });
    }
}
