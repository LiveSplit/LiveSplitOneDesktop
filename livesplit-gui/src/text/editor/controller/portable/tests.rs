//! Editing, clipboard-policy and secret-input contracts with CPU layout fixtures.
//!
//! Tests own their inputs and font contexts; native window routing belongs to the
//! separate desktop harness. Keep supplied clipboard effects local to each case.

use crate::{
    FontContext,
    appearance::theme::{Appearance, FONT_SIZE_TEXT_BOX},
    graphics::{Rect, surfaces, text::FontMgr},
    interaction::events::ModifiersState,
    text::{
        editor::{
            Deletion, EditCommand, Movement, SelectionAppearance, TextInputCaption, TextInputProps,
            controller::{
                fixtures::{controller_without_clipboard, layout},
                portable::*,
            },
            draw_text_input,
        },
        words::platform_policy::POLICY,
    },
};
use std::{slice, time::Duration};

#[test]
fn backward_word_at_a_nonempty_line_start_keeps_the_chrome_textarea_position() {
    let mut field = TextInputField::new((), "ab\nגד\n\nef\n".into(), true);
    let layouts = [layout(&mut field.input)];
    let mut controller = controller_without_clipboard();
    for (from, movement, to) in [
        (3, Movement::WordRight, 3), // Logical backward in the Hebrew line.
        ("ab\nגד\n".len(), Movement::WordLeft, "ab\nגד".len()), // Empty line.
        ("ab\nגד\n\n".len(), Movement::WordLeft, "ab\nגד\n\n".len()),
        (
            field.input.text().len(),
            Movement::WordLeft,
            field.input.text().len() - 1,
        ),
    ] {
        field.input.set_caret(from, false);
        controller.apply_edit_command(
            slice::from_mut(&mut field),
            &layouts,
            EditCommand::Move {
                movement,
                extend: false,
            },
        );
        assert_eq!(field.input.selection_range(), to..to);
    }
}

#[test]
fn vertical_movement_into_an_embedded_latin_run_uses_the_rendered_edge() {
    use crate::graphics::text::TextDirection;
    let text = "אב\nabc אבג\nדה";
    let mut field = TextInputField::new((), text.into(), true);
    field.input.set_writing_direction(Some(TextDirection::RTL));
    let layouts = [layout(&mut field.input)];
    let mut controller = controller_without_clipboard();
    for (from, movement) in [
        (0, Movement::Down),
        (text.rfind('ד').unwrap(), Movement::Up),
    ] {
        field.input.set_caret(from, false);
        controller.apply_edit_command(
            slice::from_mut(&mut field),
            &layouts,
            EditCommand::Move {
                movement,
                extend: false,
            },
        );
        let edge = text.find('a').unwrap();
        assert_eq!(field.input.selection_range(), edge..edge);
    }
}

#[test]
fn multiline_field_preserves_shift_intent_across_a_change_of_line_direction() {
    let text = "abc אבג def\nLeft to right.\nשלום עולם\nfinal";
    let mut field = TextInputField::new((), text.into(), true);
    let layouts = [layout(&mut field.input)];
    let mut controller = controller_without_clipboard();
    let mut send = |field: &mut TextInputField<()>, movement, extend| {
        controller.apply_edit_command(
            slice::from_mut(field),
            &layouts,
            EditCommand::Move { movement, extend },
        )
    };
    let hebrew = text.find("שלום").unwrap();
    field.input.set_caret(hebrew - 1, false);
    for pos in [hebrew, hebrew - 1] {
        send(&mut field, Movement::Right, false);
        assert_eq!(field.input.selection_range(), pos..pos);
    }

    field.input.set_caret(0, false);
    for (offset, ch) in text.char_indices() {
        send(&mut field, Movement::Right, true);
        assert_eq!(field.input.selection_range(), 0..offset + ch.len_utf8());
        assert_eq!(field.input.anchor(), 0);
    }
    // The very first Shift step, even from a click inside the opposing line,
    // also follows the field. Ctrl+Shift uses the same choice at word granularity.
    field.input.set_caret(hebrew, false);
    send(&mut field, Movement::WordRight, true);
    let word = if POLICY.skip_spaces_forward {
        "שלום "
    } else {
        "שלום"
    };
    assert_eq!(field.input.selection_range(), hebrew..hebrew + word.len());
}

#[test]
fn explicit_rtl_arrows_extend_from_the_anchor_and_collapse_at_the_visual_edge() {
    use crate::graphics::text::TextDirection;
    let mut field = TextInputField::new((), "אבג abc דהו".into(), true);
    field.input.set_writing_direction(Some(TextDirection::RTL));
    let layouts = [layout(&mut field.input)];
    let mut controller = controller_without_clipboard();
    let start = field.input.text().find("abc").unwrap() + 1;
    let target = start - 1;
    for extend in [false, true] {
        field.input.set_caret(start, false);
        assert!(controller.apply_edit_command(
            slice::from_mut(&mut field),
            &layouts,
            EditCommand::Move {
                movement: Movement::Right,
                extend
            }
        ));
        assert_eq!(field.input.display_caret(), Some(target));
        assert_eq!(field.input.anchor(), if extend { start } else { target });
    }
    field.input.set_selection(start, start + 1);
    controller.apply_edit_command(
        slice::from_mut(&mut field),
        &layouts,
        EditCommand::Move {
            movement: Movement::Right,
            extend: false,
        },
    );
    let edge = start + 1;
    assert_eq!(field.input.selection_range(), edge..edge);
}

#[test]
fn edit_context_tracks_history_and_invalidates_focus_without_native_services() {
    let mut fields = [
        TextInputField::new((), "first".into(), false),
        TextInputField::new((), "second".into(), false),
    ];
    let mut controller = controller_without_clipboard();
    let before = controller.editing(&fields).unwrap();
    assert!(!before.availability.can_undo && !before.availability.can_redo);
    assert!(before.availability.can_select_all);
    assert!(!before.availability.can_paste && !before.availability.can_copy);
    fields[0].input.insert_text(" edited");
    let edited = controller.editing(&fields).unwrap();
    assert!(before.target.matches(&edited.target));
    assert!(edited.availability.can_undo && !edited.availability.can_redo);
    fields[0].input.undo();
    assert!(controller.editing(&fields).unwrap().availability.can_redo);

    controller.set_focused_field(&mut fields, Some(1));
    assert!(!before.target.is_live());
    let second = controller.editing(&fields).unwrap();
    assert!(!second.target.matches(&edited.target));
    controller.set_focused_field(&mut fields, Some(0));
    let refocused = controller.editing(&fields).unwrap();
    assert!(!refocused.target.matches(&before.target));
    controller.set_focused_field(&mut fields, None);
    assert!(controller.editing(&fields).is_none());
    assert!(!refocused.target.is_live());
}

#[test]
fn context_menu_undo_and_redo_follow_the_focused_fields_history() {
    let mut fields = [TextInputField::new((), "before".into(), false)];
    let mut controller = controller_without_clipboard();
    let before = controller.focused_context_menu_state(&fields).unwrap();
    assert!(!before.can_undo && !before.can_redo);

    fields[0].input.set_selection(0, "before".len());
    fields[0].input.insert_text("after");
    let edited = controller.focused_context_menu_state(&fields).unwrap();
    assert!(edited.can_undo && !edited.can_redo);
    assert!(controller.apply_context_menu_action(&mut fields, TextInputContextMenuAction::Undo));
    assert_eq!(fields[0].input.text(), "before");

    let undone = controller.focused_context_menu_state(&fields).unwrap();
    assert!(!undone.can_undo && undone.can_redo);
    assert!(controller.apply_context_menu_action(&mut fields, TextInputContextMenuAction::Redo));
    assert_eq!(fields[0].input.text(), "after");
}

#[test]
fn declaring_clipboard_actions_does_not_open_a_connection() {
    let mut fields = [TextInputField::new((), "segment".into(), false)];
    let mut controller = TextInputController::new();

    for masked in [false, true, false] {
        fields[0].input.set_secret(masked);
        controller.apply_edit_command(&mut fields, &[], EditCommand::SelectAll);
        let actions = controller.editing(&fields).unwrap().availability;
        assert_eq!(actions.can_copy, !masked);
        assert_eq!(actions.can_cut, !masked);
        assert!(actions.can_paste);
        assert!(!controller.engine.clipboard.as_ref().unwrap().is_connected());
    }
}

#[test]
#[ignore = "reads and overwrites a disposable desktop session's clipboard"]
fn copy_cut_and_paste_across_controllers_use_the_system_clipboard() {
    let clipboard = TextClipboard::default();
    for (command, expected) in [(EditCommand::Copy, "split 中"), (EditCommand::Cut, "split")] {
        // No other editor has opened the clipboard when the source closes. On
        // managerless X11 only the application's connection can serve the data.
        {
            let mut source = TextInputController::with_clipboard(clipboard.clone());
            let mut from = [TextInputField::new((), "split 中".into(), false)];
            from[0].input.set_selection(0, expected.len());
            source.apply_edit_command(&mut from, &[], command);
            if command == EditCommand::Cut {
                assert_eq!(from[0].input.text(), " 中");
            }
        }

        // An independent controller reads the actual system selection. A cache
        // of what the application last wrote could not satisfy this paste.
        let mut target = TextInputController::new();
        let mut to = [TextInputField::new((), String::new(), false)];
        assert!(target.focused_context_menu_state(&to).unwrap().can_paste);
        assert!(target.apply_edit_command(&mut to, &[], EditCommand::Paste));
        assert_eq!(to[0].input.text(), expected);
    }
}

#[test]
fn keyboard_context_menu_preserves_unicode_selection_and_secret_export_policy() {
    let mut fields = [
        TextInputField::new((), "é🔒中".into(), false),
        TextInputField::new((), "other".into(), false),
    ];
    let mut controller = controller_without_clipboard();
    controller.set_focused_field(&mut fields, Some(0));
    fields[0].input.set_selection(2, 6);

    for secret in [false, true] {
        fields[0].input.set_secret(secret);
        let selection = fields[0].input.selection_range();
        let state = controller.focused_context_menu_state(&fields).unwrap();
        assert_eq!(state.can_cut, !secret);
        assert_eq!(state.can_copy, !secret);
        assert!(state.can_delete && state.can_select_all);
        assert_eq!(fields[0].input.selection_range(), selection);
        assert_eq!(fields[0].input.text(), "é🔒中");
        assert_eq!(controller.focused_field(), Some(0));
        assert_eq!(fields[1].input.text(), "other");
    }

    controller.set_focused_field(&mut fields, None);
    assert!(controller.focused_context_menu_state(&fields).is_none());
}

#[test]
fn keyboard_menu_follows_the_active_end_before_repaint_and_after_a_field_moves() {
    let mut fields = [TextInputField::new((), "é🔒中 field".into(), false)];
    let mut controller = controller_without_clipboard();
    controller.set_focused_field(&mut fields, Some(0));

    // Retain one paragraph while selection changes in both directions and the
    // container moves. Compare to the caret a fresh paint would actually show.
    let layouts = [layout(&mut fields[0].input)];
    let bounds = Rect::from_xywh(47.0, 23.0, 320.0, 80.0);
    let mut positions = Vec::new();
    for (anchor, caret) in [(2, 9), (9, 2)] {
        fields[0].input.set_selection(anchor, caret);
        let (_, point) = controller
            .keyboard_context_menu(&fields, &layouts, bounds)
            .unwrap();
        let painted = layout(&mut fields[0].input).ime_cursor_area().unwrap();
        assert_eq!(
            point,
            bounds.tl() + Point::new(painted.position.x, painted.position.y + painted.size.1)
        );
        assert_eq!(fields[0].input.anchor(), anchor);
        assert_eq!(fields[0].input.display_caret(), Some(caret));
        positions.push(point);
    }
    assert!(positions[0].x > positions[1].x);

    // Focus is possible before the first frame has shaped any glyphs.
    let (_, point) = controller
        .keyboard_context_menu(&fields, &[], bounds)
        .unwrap();
    assert_eq!(point, Point::new(bounds.left, bounds.bottom));
}

#[test]
fn keyboard_menu_uses_the_drawn_caret_for_multiline_empty_and_masked_fields() {
    let bounds = Rect::from_wh(320.0, 80.0);
    for (value, multiline, masked) in [
        ("first\nsecond", true, false),
        ("", false, false),
        ("é🔒中", false, true),
    ] {
        let mut fields = [TextInputField::new((), value.into(), multiline)];
        fields[0].input.set_secret(masked);
        let mut controller = controller_without_clipboard();
        controller.set_focused_field(&mut fields, Some(0));
        fields[0].input.set_caret(value.len(), false);
        let layouts = [layout(&mut fields[0].input)];
        let painted = layouts[0].ime_cursor_area().unwrap();
        let (_, point) = controller
            .keyboard_context_menu(&fields, &layouts, bounds)
            .unwrap();
        assert_eq!(
            point,
            Point::new(painted.position.x, painted.position.y + painted.size.1)
        );
    }
}

#[test]
fn supplied_click_limits_control_word_and_line_selection_without_sleeping() {
    let slow = ClickSettings::within_radius(Duration::from_millis(900), 6.0).unwrap();
    let fast = ClickSettings::within_radius(Duration::from_millis(450), 6.0).unwrap();
    let narrow = ClickSettings::within_rectangle(
        Duration::from_millis(900),
        Rect::new(-1.0, -1.0, 1.0, 1.0),
    )
    .unwrap();
    let start = Instant::now();
    let point = Point::new(30.0, 20.0);

    for (settings, elapsed_ms, offset, selects_word) in [
        (slow, 700, 0.0, true),
        (fast, 700, 0.0, false),
        (slow, 900, 0.0, true),
        (slow, 901, 0.0, false),
        (slow, 100, 2.0, true),
        (narrow, 100, 2.0, false),
        (ClickSettings::SINGLE, 0, 0.0, false),
    ] {
        let mut controller = controller_without_clipboard();
        let mut field = TextInputField::new((), "alpha beta".into(), false);
        let layouts = [layout(&mut field.input)];
        controller.begin_mouse_selection(
            slice::from_mut(&mut field),
            &layouts,
            point,
            slow,
            start,
            None,
        );

        controller.begin_mouse_selection(
            slice::from_mut(&mut field),
            &layouts,
            point + Point::new(offset, 0.0),
            settings,
            start + Duration::from_millis(elapsed_ms),
            None,
        );

        assert_eq!(field.input.has_selection(), selects_word);

        if selects_word {
            // Windows selects the spaces after a double-clicked word as well.
            let word = if POLICY.select_trailing_spaces {
                "alpha "
            } else {
                "alpha"
            };
            assert_eq!(&field.input.text()[field.input.selection_range()], word);

            controller.begin_mouse_selection(
                slice::from_mut(&mut field),
                &layouts,
                point,
                settings,
                start + Duration::from_millis(elapsed_ms + 100),
                None,
            );

            assert_eq!(field.input.selection_range(), 0.."alpha beta".len());

            controller.begin_mouse_selection(
                slice::from_mut(&mut field),
                &layouts,
                point,
                settings,
                start + Duration::from_millis(elapsed_ms + 200),
                None,
            );
            assert_eq!(field.input.selection_range(), 0.."alpha beta".len());
        }
    }
}

/// A point over the character starting at `index`, found by hit testing.
#[track_caller]
fn point_over(layout: &TextInputLayout, input: &TextInput, index: usize) -> Point {
    (0..100)
        .step_by(4)
        .flat_map(|y| (0..400).map(move |x| Point::new(x as f32, y as f32)))
        .find(|&point| {
            let hit = layout.hit_test(input, point);
            hit.text_index == index && hit.character == index
        })
        .expect("the character is laid out")
}

#[test]
fn shift_click_extends_from_the_field_anchor_during_composition() {
    let mut controller = controller_without_clipboard();
    let mut field = TextInputField::new((), "alpha beta".into(), false);
    controller.set_focused_field(slice::from_mut(&mut field), Some(0));
    field.input.set_caret(0, false);
    field.input.set_preedit("字".into(), None);
    let layouts = [layout(&mut field.input)];
    let point = point_over(&layouts[0], &field.input, 3);
    controller.handle_modifiers_changed(ModifiersState::SHIFT);

    controller.begin_mouse_selection(
        slice::from_mut(&mut field),
        &layouts,
        point,
        ClickSettings::SINGLE,
        Instant::now(),
        None,
    );
    assert_eq!(field.input.selection_range(), 0..3);
    assert!(field.input.has_active_preedit());
}

#[test]
fn dragging_after_multiple_clicks_extends_by_whole_units() {
    let settings = ClickSettings::within_radius(Duration::from_millis(900), 6.0).unwrap();
    let start = Instant::now();
    // Windows selects "beta " with the space after it.
    let beta_end = if POLICY.select_trailing_spaces {
        11
    } else {
        10
    };

    for (clicks, over, expected) in [
        // A stationary release keeps the click extent. The first real move
        // event, even at the press coordinates, switches to word granularity.
        (2, None, (6, beta_end)),
        (2, Some(7), (6, 10)),
        // A double-click on "beta", then a drag over "gamma" and over "alpha".
        (2, Some(13), (6, 16)),
        (2, Some(1), (10, 0)),
        // A triple-click selects the first line, then a drag adds "next".
        (3, Some(18), (0, 21)),
    ] {
        let mut controller = controller_without_clipboard();
        let text = if clicks == 3 {
            "alpha beta gamma
next"
        } else {
            "alpha beta gamma"
        };
        let mut field = TextInputField::new((), text.into(), clicks == 3);
        let layouts = [layout(&mut field.input)];
        let press = point_over(&layouts[0], &field.input, 7);

        for click in 0..clicks {
            controller.begin_mouse_selection(
                slice::from_mut(&mut field),
                &layouts,
                press,
                settings,
                start + Duration::from_millis(10 * click),
                None,
            );
        }

        if clicks == 2 {
            assert_eq!(field.input.selection_range(), 6..beta_end);
        }

        assert!(controller.captures_pointer());
        if let Some(over) = over {
            let target = point_over(&layouts[0], &field.input, over);
            assert!(controller.handle_pointer(
                slice::from_mut(&mut field),
                &layouts,
                FieldPointer::Move(target),
                None,
                None
            ));
        }

        let before_release = (field.input.anchor(), field.input.display_caret().unwrap());
        assert_eq!(
            before_release, expected,
            "{clicks} clicks, then move to {over:?}"
        );
        controller.handle_pointer(
            slice::from_mut(&mut field),
            &layouts,
            FieldPointer::Button {
                position: controller.cursor_position,
                state: ElementState::Released,
                button: MouseButton::Left,
                clicks: settings,
            },
            None,
            None,
        );
        assert!(!controller.captures_pointer());
        assert_eq!(
            (field.input.anchor(), field.input.display_caret().unwrap()),
            before_release
        );
    }
}

#[test]
fn masked_word_actions_do_not_disclose_segmentation() {
    let mut controller = controller_without_clipboard();

    // Include punctuation, whitespace, newlines and scripts with different
    // segmentation rules. Every caret position must have the same policy.
    // Test the translated intentions: native word shortcuts differ by platform
    // and are covered by the keyboard/backend tests, independently of masking.
    // A masked RTL value, including one with a hidden paragraph break, must
    // keep the same physical word-arrow directions as the visible LTR bullets.
    for text in [
        "alpha beta!",
        "a, b.\nnext",
        "日本語 한국어 中文",
        "אבג",
        "abc\nאב",
    ] {
        let mut field = TextInputField::new((), text.into(), true);
        field.input.set_secret(true);

        for position in text
            .char_indices()
            .map(|(index, _)| index)
            .chain([text.len()])
        {
            for extend in [false, true] {
                for (movement, target) in
                    [(Movement::WordLeft, 0), (Movement::WordRight, text.len())]
                {
                    field.input.set_caret(position, false);
                    assert!(controller.apply_edit_command(
                        slice::from_mut(&mut field),
                        &[],
                        EditCommand::Move { movement, extend },
                    ));
                    assert_eq!(field.input.anchor(), if extend { position } else { target });

                    assert_eq!(
                        field.input.selection_range(),
                        if extend {
                            position.min(target)..position.max(target)
                        } else {
                            target..target
                        }
                    );
                }
            }

            for (deletion, remaining) in [
                (Deletion::WordBackward, &text[position..]),
                (Deletion::WordForward, &text[..position]),
            ] {
                field.input.set_text_and_reset_history(text.into());
                field.input.set_caret(position, false);
                assert!(controller.apply_edit_command(
                    slice::from_mut(&mut field),
                    &[],
                    EditCommand::Delete(deletion),
                ));
                assert_eq!(field.input.text(), remaining);

                if remaining != text {
                    assert!(field.input.undo());
                    assert_eq!(field.input.text(), text);
                }
            }
        }
    }
}

#[test]
fn masked_character_and_endpoint_actions_work_and_revealing_restores_words() {
    let mut controller = controller_without_clipboard();
    let mut field = TextInputField::new((), "alpha beta".into(), false);
    field.input.set_secret(true);
    let layouts = [layout(&mut field.input)];

    for (movement, target) in [
        (Movement::Left, 3),
        (Movement::Right, 5),
        (Movement::LineStart, 0),
        (Movement::LineEnd, 10),
    ] {
        field.input.set_caret(4, false);
        assert!(controller.apply_edit_command(
            slice::from_mut(&mut field),
            &layouts,
            EditCommand::Move {
                movement,
                extend: false,
            },
        ));
        assert_eq!(field.input.anchor(), target);
        assert!(!field.input.has_selection());
    }

    for visible in [false, true, false] {
        field.input.set_secret_visible(visible);
        field.input.set_caret(10, false);

        controller.apply_edit_command(
            slice::from_mut(&mut field),
            &layouts,
            EditCommand::Move {
                movement: Movement::WordLeft,
                extend: false,
            },
        );

        assert_eq!(field.input.anchor(), if visible { 6 } else { 0 });
        field.input.set_caret(0, false);

        controller.apply_edit_command(
            slice::from_mut(&mut field),
            &layouts,
            EditCommand::Move {
                movement: Movement::WordRight,
                extend: false,
            },
        );

        // Windows moves on to the next word's start; elsewhere, to the end.
        let word_end = if POLICY.skip_spaces_forward { 6 } else { 5 };
        assert_eq!(field.input.anchor(), if visible { word_end } else { 10 });
    }
}

#[test]
fn masked_multiple_clicks_select_all_including_hidden_line_breaks() {
    for text in ["alpha beta!", "first\nsecond", "日本語 한국어 中文"] {
        let mut controller = controller_without_clipboard();
        let clicks = ClickSettings::within_radius(Duration::from_secs(60), 6.0).unwrap();
        let mut field = TextInputField::new((), text.into(), true);
        field.input.set_secret(true);
        let layouts = [layout(&mut field.input)];
        let point = Point::new(30.0, 20.0);

        for count in 1..=3 {
            controller.begin_mouse_selection(
                slice::from_mut(&mut field),
                &layouts,
                point,
                clicks,
                Instant::now(),
                None,
            );

            if count > 1 {
                assert_eq!(field.input.selection_range(), 0..text.len());
            }
        }
    }
}

#[test]
fn secret_ime_keeps_cjk_composition_and_sensitive_hints_when_revealed() {
    use crate::interaction::events::ImeHint;

    let mut controller = controller_without_clipboard();
    let mut field = TextInputField::new((), "existing secret ".into(), false);
    field.input.set_secret(true);
    let layouts = [layout(&mut field.input)];
    let mut expected = field.input.text().to_owned();

    for (preedit, committed) in [
        ("にほんご", "日本語"),
        ("ㅎ", "한국어"),
        ("zhongwen", "中文"),
    ] {
        assert!(controller.ime_allowed());

        controller.handle_ime_event(
            slice::from_mut(&mut field),
            Ime::Preedit(preedit.into(), Some((0, preedit.len()))),
        );

        assert_eq!(field.input.text(), expected);
        assert!(field.input.has_active_preedit());
        // Normal application navigation must not take over an IME's active
        // composition; its own candidate/conversion controls remain usable.
        assert!(!controller.handle_named_key(
            slice::from_mut(&mut field),
            &layouts,
            NamedKey::ArrowLeft
        ));
        assert!(!controller.handle_named_key(
            slice::from_mut(&mut field),
            &layouts,
            NamedKey::Enter
        ));
        controller.handle_ime_event(slice::from_mut(&mut field), Ime::Commit(committed.into()));
        expected.push_str(committed);
        assert_eq!(field.input.text(), expected);
        assert!(!field.input.has_active_preedit());
    }

    // Change the grammar after layout. The controller must report the live
    // field's privacy before its numeric keyboard preference.
    field.input.set_numeric_input(true);
    for visible in [false, true, false] {
        field.input.set_secret_visible(visible);
        let area = controller
            .ime_cursor_area(slice::from_ref(&field), &layouts)
            .unwrap();
        assert_eq!(area.hint, ImeHint::SENSITIVE_DATA);
        assert!(controller.ime_allowed());
    }

    field.input.set_secret(false);
    assert_eq!(
        controller
            .ime_cursor_area(slice::from_ref(&field), &layouts)
            .unwrap()
            .hint,
        ImeHint::NUMBER
    );

    field.input.set_numeric_input(false);
    assert_eq!(
        controller.ime_cursor_area(&[field], &layouts).unwrap().hint,
        ImeHint::NONE
    );
}

#[test]
fn masked_copy_and_cut_never_reach_the_clipboard() {
    let mut input = TextInput::new("a🔒b".into(), false);
    input.set_secret(true);
    input.set_selection(1, 5);

    for cut in [false, true] {
        assert!(!TextInputController::transfer_selection(
            &mut input,
            cut,
            |_| { panic!("masked text reached the clipboard writer") }
        ));
        assert_eq!(input.text(), "a🔒b");
        assert_eq!(input.selected_text().as_deref(), Some("🔒"));
        assert!(!input.undo());
    }
}

#[test]
fn revealing_enables_exports_and_cut_preserves_text_on_clipboard_failure() {
    let mut input = TextInput::new("a🔒b".into(), false);
    input.set_secret(true);
    input.set_secret_visible(true);
    input.set_selection(1, 5);
    // A sink keeps this test independent of the user's actual clipboard while
    // exercising the same export and deletion path used by shortcuts and menus.
    let mut clipboard = String::from("previous clipboard contents");
    assert!(TextInputController::transfer_selection(
        &mut input,
        false,
        |text| {
            clipboard = text;
            true
        }
    ));
    assert_eq!(clipboard, "🔒");
    assert_eq!(input.text(), "a🔒b");
    assert!(!TextInputController::transfer_selection(
        &mut input,
        true,
        |_| false
    ));
    assert_eq!(input.selected_text().as_deref(), Some("🔒"));
    assert_eq!(input.text(), "a🔒b");
    assert!(TextInputController::transfer_selection(
        &mut input,
        true,
        |_| true
    ));
    assert_eq!(input.text(), "ab");
    assert!(input.undo());
    assert_eq!(input.text(), "a🔒b");
    input.set_secret_visible(false);
    assert!(!TextInputController::transfer_selection(
        &mut input,
        false,
        |_| { panic!("remasking failed to block export") }
    ));
    input.set_secret(false);
    assert!(TextInputController::transfer_selection(
        &mut input,
        false,
        |_| true
    ));
}

#[test]
fn context_menu_tracks_visibility_while_preserving_delete_and_select_all() {
    let mut field = TextInputField::new((), "secret".into(), false);
    field.input.set_secret(true);
    let mut controller = controller_without_clipboard();
    let mut surface = surfaces::raster_n32_premul((320, 40)).unwrap();

    for visible in [false, true, false] {
        field.input.set_secret_visible(visible);
        field.input.select_all();

        let layout = draw_text_input(
            surface.canvas(),
            &FontContext::new(FontMgr::new()),
            &mut field.input,
            &Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX),
            TextInputProps {
                caption: TextInputCaption::None,
                inline_preview: None,
                trailing_text: "",
                spin_buttons: None,
                suggestion_button: false,
                status: None,
                trailing_button_width: 0.0,
                outer_rect: Rect::from_xywh(0.0, 0.0, 320.0, 40.0),
                selection: SelectionAppearance::new(true, true),
                focused: true,
                caret_visible: true,
            },
        );

        let state = controller
            .prepare_context_menu(
                slice::from_mut(&mut field),
                &[layout],
                Point::new(20.0, 20.0),
            )
            .unwrap();
        assert_eq!(state.can_copy, visible);
        assert_eq!(state.can_cut, visible);
        assert!(state.can_delete);
        assert!(state.can_select_all);
    }
}

#[test]
fn the_focused_field_shares_its_excerpt_and_applies_surrounding_deletions() {
    use crate::interaction::events::Ime;
    use std::rc::Rc;

    let mut controller = controller_without_clipboard();
    let mut field = TextInputField::new((), "alpha beta".into(), false);
    controller.set_focused_field(slice::from_mut(&mut field), Some(0));
    field.input.set_caret(10, false);
    let layouts = [layout(&mut field.input)];
    let excerpt = |controller: &TextInputController, field: &TextInputField<()>| {
        controller
            .ime_cursor_area(slice::from_ref(field), &layouts)
            .expect("the focused field has a caret area")
            .surrounding
            .expect("an ordinary field shares an excerpt")
    };

    let first = excerpt(&controller, &field);
    assert_eq!((first.text(), first.cursor()), ("alpha beta", 10));
    // Unchanged fields reuse the excerpt instead of copying text per frame.
    assert!(Rc::ptr_eq(&first, &excerpt(&controller, &field)));

    // The input method's view of the text is unknown: nothing is deleted.
    assert!(!controller.handle_ime_event(
        slice::from_mut(&mut field),
        Ime::DeleteSurrounding {
            before_bytes: 4,
            after_bytes: 0,
            surrounding: None,
        },
    ));
    assert_eq!(field.input.text(), "alpha beta");

    assert!(controller.handle_ime_event(
        slice::from_mut(&mut field),
        Ime::DeleteSurrounding {
            before_bytes: 4,
            after_bytes: 0,
            surrounding: Some((*first).clone()),
        },
    ));
    assert_eq!(field.input.text(), "alpha ");
    assert_eq!(excerpt(&controller, &field).text(), "alpha ");

    // A request beyond the text is dropped whole.
    let current = (*excerpt(&controller, &field)).clone();
    assert!(!controller.handle_ime_event(
        slice::from_mut(&mut field),
        Ime::DeleteSurrounding {
            before_bytes: 100,
            after_bytes: 0,
            surrounding: Some(current),
        },
    ));
    assert_eq!(field.input.text(), "alpha ");
}

#[test]
fn selected_field_text_is_exported_once_and_revealed_secrets_stay_private() {
    use crate::interaction::text_drag::fixtures::Receiver;

    for (secret, visible) in [(false, false), (true, false), (true, true)] {
        let mut controller = controller_without_clipboard();
        let receiver = Receiver::default();
        let mut fields = [TextInputField::new((), "drag Grüße 🎨".to_owned(), false)];
        fields[0].input.set_secret(secret);
        fields[0].input.set_secret_visible(visible);
        let end = fields[0].input.text().len();
        fields[0].input.set_selection(end, 0);
        let layouts = [layout(&mut fields[0].input)];
        let press =
            layouts[0].caret_rect(&fields[0].input).unwrap().center() + Point::new(4.0, 0.0);
        let button = |state| FieldPointer::Button {
            position: press,
            state,
            button: MouseButton::Left,
            clicks: ClickSettings::SINGLE,
        };
        for event in [
            button(ElementState::Pressed),
            FieldPointer::Move(press + Point::new(2.0, 0.0)),
            FieldPointer::Move(press + Point::new(5.0, 0.0)),
            FieldPointer::Move(press + Point::new(20.0, 0.0)),
            button(ElementState::Released),
        ] {
            controller.handle_pointer(&mut fields, &layouts, event, Some(&receiver), None);
        }
        let drops = receiver.0.borrow();
        if secret {
            assert!(drops.is_empty());
        } else {
            assert_eq!(drops.len(), 1);
            assert_eq!(drops[0].0, fields[0].input.text());
            assert!(drops[0].1.is_some());
            assert_eq!(fields[0].input.selection_range(), 0..end);
        }
    }
}

#[test]
fn text_drop_uses_the_point_and_keeps_hover_out_of_focus_and_history() {
    use crate::{TextDrop, interaction::text_drag::Operation};
    use std::cell::Cell;

    for (multiline, expected) in [(false, "Ω 🎨"), (true, "Ω\n🎨")] {
        let mut controller = controller_without_clipboard();
        let mut fields = [TextInputField::new((), "ab".into(), multiline)];
        controller.set_focused_field(&mut fields, None);
        fields[0].input.set_caret(1, false);
        let layouts = [layout(&mut fields[0].input)];
        let position = layouts[0].caret_rect(&fields[0].input).unwrap().center();
        fields[0].input.select_all();
        let caret = Cell::new(None);
        let hover = TextDrop {
            position,
            operation: Operation::Copy,
            origin: None,
            text: None,
            caret: &caret,
        };

        assert!(!controller.text_drop(&mut fields, &layouts, Some(Rect::default()), hover));
        assert!(!hover.accepted());
        assert!(!controller.text_drop(&mut fields, &layouts, None, hover));
        assert!(hover.accepted());
        assert_eq!(controller.focused_field(), None);
        assert_eq!(fields[0].input.selection_range(), 0..2);
        assert!(!fields[0].input.can_undo());

        caret.set(None);
        let drop = TextDrop {
            text: Some("Ω\r\n🎨"),
            ..hover
        };
        assert!(controller.text_drop(&mut fields, &layouts, None, drop));
        assert_eq!(controller.focused_field(), Some(0));
        assert_eq!(fields[0].input.text(), format!("a{expected}b"));
        assert_eq!(fields[0].input.selected_text().as_deref(), Some(expected));
        assert!(fields[0].input.undo());
        assert_eq!(fields[0].input.text(), "ab");
        assert!(!fields[0].input.can_undo());
    }
}

#[test]
fn only_an_inserted_move_in_the_same_editor_removes_the_source() {
    use crate::{TextDrop, interaction::text_drag::Operation};
    use std::cell::Cell;

    for (local, operation, remove) in [
        (true, Operation::Move, true),
        (true, Operation::Copy, false),
        // A foreign application may report a native move even for an export.
        (false, Operation::Move, false),
        (false, Operation::Copy, false),
    ] {
        let mut source = controller_without_clipboard();
        let mut target = controller_without_clipboard();
        let mut from = [TextInputField::new((), "🎨".into(), false)];
        let mut to = [TextInputField::new((), String::new(), false)];
        from[0].input.select_all();
        let origin = from[0].input.begin_text_drag().unwrap();
        let layouts = [layout(&mut to[0].input)];
        let position = layouts[0].caret_rect(&to[0].input).unwrap().center();
        let caret = Cell::new(None);
        let hover = TextDrop {
            position,
            operation,
            origin: local.then_some(&origin),
            text: None,
            caret: &caret,
        };
        target.text_drop(&mut to, &layouts, None, hover);
        assert!(hover.accepted());
        assert!(hover.moved_origin().is_none());

        caret.set(None);
        let drop = TextDrop {
            text: Some(origin.text()),
            ..hover
        };
        assert!(drop.moved_origin().is_none());
        assert!(target.text_drop(&mut to, &layouts, None, drop));
        if let Some(accepted) = drop.moved_origin() {
            assert!(source.finish_text_move(&mut from, accepted));
        }
        assert_eq!(to[0].input.text(), "🎨");
        assert_eq!(from[0].input.text(), if remove { "" } else { "🎨" });
    }
}

#[test]
fn moving_the_selection_in_place_is_one_undoable_edit() {
    use crate::{TextDrop, interaction::text_drag::Operation};
    use std::cell::Cell;

    for (at, result) in [(0, "🎨abcd"), (6, "ab🎨cd"), (8, "abcd🎨")] {
        let mut controller = controller_without_clipboard();
        let mut fields = [TextInputField::new((), "ab🎨cd".into(), false)];
        fields[0].input.set_caret(at, false);
        let layouts = [layout(&mut fields[0].input)];
        let position = layouts[0].caret_rect(&fields[0].input).unwrap().center();
        fields[0].input.set_selection(6, 2);
        let origin = fields[0].input.begin_text_drag().unwrap();
        let caret = Cell::new(None);
        let drop = TextDrop {
            position,
            operation: Operation::Move,
            origin: Some(&origin),
            text: Some("🎨"),
            caret: &caret,
        };
        let moved = controller.text_drop(&mut fields, &layouts, None, drop);
        assert_eq!(moved, at != 6);
        assert_eq!(fields[0].input.text(), result);
        if moved {
            assert!(!controller.finish_text_move(&mut fields, &origin));
            assert!(fields[0].input.undo());
            assert_eq!(
                (fields[0].input.text(), fields[0].input.anchor()),
                ("ab🎨cd", 6)
            );
            assert_eq!(fields[0].input.selection_range(), 2..6);
            assert!(!fields[0].input.can_undo());
        } else {
            fields[0]
                .input
                .set_text_and_reset_history("new text".into());
            assert!(!controller.finish_text_move(&mut fields, &origin));
            assert_eq!(fields[0].input.text(), "new text");
        }
    }
}
