//! Native TSF edit sessions on a retained splits table row. Fixtures own the
//! field, its focus and the CPU renderer. Windows runs the document manager
//! on the test thread, with keyboard processors disabled and no desktop HWND.

use crate::ui::windows::editors::splits::segments::{
    SegmentCellChrome,
    table::{
        appearance_tests::{draw, layout},
        row::{
            SegmentsTableRowWidget,
            appearance_tests::{BOUNDS, row},
        },
    },
};
use livesplit_gui::{
    FontContext,
    graphics::{Rect, text::FontMgr},
    theme::{Appearance, LiveAppearance},
    tsf::test_support::{Document, IS_DEFAULT, IS_NUMBER, IS_PRIVATE},
    widgets::{TextInputHandle, Widget},
};
use std::error::Error;

#[track_caller]
fn focused_row() -> (
    SegmentsTableRowWidget,
    TextInputHandle<SegmentCellChrome>,
    FontContext,
) {
    let fonts = FontContext::new(FontMgr::new());
    let (mut row, name) = row(LiveAppearance::new(Appearance::Dark).reader());
    layout(&mut row, &fonts, BOUNDS);
    assert!(row.focus_first());
    // The icon button precedes the name in this row's tab order.
    if row.editing().is_none() {
        assert!(row.advance_focus_within(false));
    }
    (row, name, fonts)
}

/// Exercise Windows' document manager against the retained editor used in a real
/// splits row. A controlled service selects ranges independently of the caret.
#[test]
fn tsf_service_edits_and_locates_the_mounted_split_name() -> Result<(), Box<dyn Error>> {
    let (mut row, name, fonts) = focused_row();
    let initial = "🌲 Forest Temple";
    name.with_field_mut(|field| field.input.set_text_and_reset_history(initial.into()));
    draw(&mut row, &fonts);
    let document = Document::attach(&row.editing().unwrap())?;
    // The emoji contributes two UTF-16 units and four UTF-8 bytes.
    assert!(document.phrase_prediction_enabled()?);
    let forest = 3..9;
    let (selection, text, (bounds, clipped)) =
        document.read(|edit| Ok((edit.selection()?, edit.text(3..9)?, edit.bounds(3..9)?)))?;
    assert_eq!(text, "Forest");
    assert_eq!(document.query_insert(3..9, 2)?, 3..5);
    assert_eq!(document.query_insert(16..16, 3)?, 16..19);
    assert!(document.query_insert(1..2, 1).is_err());
    assert_eq!(document.read(|e| e.scope_ranges(3..9))?, 1);
    assert_eq!(selection, 16..16);
    assert!(bounds.right > bounds.left && bounds.bottom > bounds.top && !clipped);
    let control = document.read(|edit| edit.control_bounds())?;
    assert!(control.left <= bounds.left && bounds.right <= control.right);
    assert!(control.top <= bounds.top && bounds.bottom <= control.bottom);
    let (caret, _) = document.read(|edit| edit.bounds(3..3))?;
    assert!(caret.right > caret.left && caret.right - caret.left < bounds.right - bounds.left);
    let other = document.read(|edit| edit.bounds(10..16))?;
    assert!(other.0.left >= bounds.right);

    assert!(document.layout_changed((65, 33), 1.0)?);
    draw(&mut row, &fonts);
    assert!(!document.layout_changed((65, 33), 1.0)?);
    let (moved, _) = document.read(|edit| edit.bounds(3..9))?;
    assert_eq!((moved.left - bounds.left, moved.top - bounds.top), (65, 33));

    document.layout_changed((65, 33), 1.5)?;
    let (scaled, _) = document.read(|edit| edit.bounds(3..9))?;
    assert!(((scaled.left - 65) as f32 - bounds.left as f32 * 1.5).abs() <= 2.0);
    assert!(((scaled.right - 65) as f32 - bounds.right as f32 * 1.5).abs() <= 2.0);

    let clipped_at = (bounds.left + bounds.right) as f32 / 2.0;
    row.set_viewport(Rect::new(
        clipped_at,
        BOUNDS.top,
        BOUNDS.right,
        BOUNDS.bottom,
    ));
    draw(&mut row, &fonts);
    document.layout_changed((0, 0), 1.0)?;
    let (partial, cut) = document.read(|edit| edit.bounds(3..9))?;
    assert!(cut && partial.left > bounds.left && partial.right == bounds.right);

    document.write(move |edit| {
        edit.replace(forest, "森")?;
        edit.replace(5..11, "神殿")?;
        assert_eq!(edit.text(3..7)?, "森 神殿");
        Ok(())
    })?;
    assert_eq!(name.text(), "🌲 森 神殿");
    name.with_field_mut(|field| assert!(field.input.undo()));
    assert_eq!(name.text(), initial);

    // A service may also delete a range directly, without opening a composition.
    document.field_changed()?;
    document.write(|edit| edit.replace(0..2, ""))?;
    assert_eq!(name.text(), " Forest Temple");
    assert_eq!(document.read(|edit| edit.selection())?, 0..0);
    assert_eq!(document.reconversion_size(), 0);
    name.with_field_mut(|field| assert!(field.input.undo()));
    assert_eq!(name.text(), initial);

    row.set_viewport(BOUNDS);
    let long = "道".repeat(300) + "終";
    name.with_field_mut(|f| f.input.set_text_and_reset_history(long));
    document.field_changed()?;
    draw(&mut row, &fonts);
    assert_eq!(
        document.read(|edit| edit.text(0..301))?,
        "道".repeat(300) + "終"
    );
    let (hidden, cut) = document.read(|edit| edit.bounds(0..1))?;
    assert!(cut && hidden.left == hidden.right);
    name.with_field_mut(|f| f.input.set_caret(0, false));
    document.field_changed()?;
    assert_eq!(document.read(|edit| edit.selection())?, 0..0);
    draw(&mut row, &fonts);
    let (visible, cut) = document.read(|edit| edit.bounds(0..1))?;
    assert!(!cut && visible.right > visible.left);
    name.with_field_mut(|f| f.input.set_text_and_reset_history(initial.into()));

    assert!(row.clear_focus());
    assert!(row.focus_first());
    if row.editing().is_none() {
        assert!(row.advance_focus_within(false));
    }
    assert!(document.write(|edit| edit.replace(3..9, "stale")).is_err());
    assert_eq!(name.text(), initial);
    Ok(())
}

/// Read the native TSF attribute as a client. The private document must
/// expose its scope even when its credential text is kept out of the store.
#[test]
fn tsf_service_queries_scope_and_cannot_read_or_edit_a_private_value() -> Result<(), Box<dyn Error>>
{
    let (row, name, _fonts) = focused_row();
    let document = Document::attach(&row.editing().unwrap())?;
    let mut tested_private = false;
    for (numeric, private, expected) in [
        (false, false, IS_DEFAULT),
        (true, false, IS_NUMBER),
        (true, true, IS_PRIVATE),
        (false, false, IS_DEFAULT),
    ] {
        name.with_field_mut(|f| {
            f.input.set_numeric_input(numeric);
            f.input.set_secret(private);
            f.input.set_secret_visible(private);
        });
        let scope = document.read(|edit| edit.input_scope())?;
        assert_eq!(scope, expected);
        if private || tested_private {
            assert_eq!(document.keyboard_compartments()?, [i32::from(private); 2]);
        }
        if private {
            tested_private = true;
            name.with_field_mut(|f| f.input.set_selection(0, 4));
            assert_eq!(document.reconversion_size(), 0);
            assert_eq!(document.document_feed_size(), 0);
            assert!(document.character_position(0).is_none());
            assert!(document.write(|edit| edit.replace(0..0, "x")).is_err());
            let read = document.read(|edit| edit.text(0..1));
            assert!(read.map_or(true, |text| text.is_empty()));
            assert_eq!(name.text(), "editable segment");
        } else {
            // Populate Windows' text cache before hiding the document, then
            // verify that ordinary access returns when the scope changes back.
            assert_eq!(document.read(|edit| edit.text(0..16))?, "editable segment");
        }
    }
    Ok(())
}

/// Exercise the reconversion primitive across separate native edit sessions.
/// A controlled service supplies alternatives; an installed IME chooses its own.
#[test]
fn tsf_service_composes_on_committed_text_before_accepting_or_restoring_it()
-> Result<(), Box<dyn Error>> {
    let (mut row, name, fonts) = focused_row();
    let original = "🌲 森 Temple";
    name.with_field_mut(|f| f.input.set_text_and_reset_history(original.into()));
    draw(&mut row, &fonts);
    let doc = Document::attach(&row.editing().unwrap())?;
    for cancel in [true, false] {
        doc.write(|edit| edit.start_composition(3..4))?;
        name.with_field_mut(|f| assert!(f.input.has_active_preedit()));
        doc.write(|edit| edit.replace(3..4, "森林"))?;
        assert_eq!(doc.read(|edit| edit.text(3..5))?, "森林");
        let selection = doc.read(|e| e.selection())?;
        // The last paragraph contains the old preedit. A caller must retry
        // geometry after layout catches up with the new composition extent.
        assert!(doc.read(|edit| edit.bounds(3..5)).is_err());
        draw(&mut row, &fonts);
        doc.layout_changed((0, 0), 1.0)?;
        let (word, _) = doc.read(|edit| edit.bounds(3..5))?;
        let (first, _) = doc.read(|edit| edit.bounds(3..4))?;
        assert_eq!(
            (word.left, word.top, word.bottom),
            (first.left, first.top, first.bottom)
        );
        assert!(word.right > first.right);
        assert_eq!(name.text(), original);
        doc.write(move |edit| {
            if cancel {
                edit.replace(3..5, "森")?;
            }
            edit.end_composition()
        })?;
        name.with_field_mut(|f| assert!(!f.input.has_active_preedit()));
        if cancel {
            assert_eq!(name.text(), original);
            name.with_field_mut(|f| assert!(!f.input.can_undo()));
        } else {
            assert_eq!(name.text(), "🌲 森林 Temple");
            assert_eq!(doc.read(|e| e.selection())?, selection);
            name.with_field_mut(|f| assert!(f.input.undo()));
            assert_eq!(name.text(), original);
        }
    }
    Ok(())
}

/// Microsoft Japanese IME starts both operations by marking the selection
/// and replacing it with a reading. Cancelling typed input erases the mark;
/// cancelling F6 reconversion writes the original text back before ending.
#[test]
fn tsf_service_cancellation_uses_the_final_text_and_caret() -> Result<(), Box<dyn Error>> {
    let (row, name, _fonts) = focused_row();
    let original = "A🌲森Z";
    for (replacement, caret) in [("", 1), ("🌲森", 4)] {
        for end_in_next_grant in [false, true] {
            name.with_field_mut(|f| {
                f.input.set_text_and_reset_history(original.into());
                f.input.set_selection("A🌲森".len(), 1);
            });
            let doc = Document::attach(&row.editing().unwrap())?;
            assert!(doc.reconversion_size() > 0);
            doc.write(|e| {
                e.start_composition(1..4)?;
                e.replace(1..4, "あ")?;
                e.set_caret(2)
            })?;
            assert_eq!(doc.reconversion_size(), 0);
            doc.write(move |e| {
                e.replace(1..2, replacement)?;
                e.set_caret(caret)?;
                if !end_in_next_grant {
                    e.end_composition()?;
                }
                Ok(())
            })?;
            if end_in_next_grant {
                doc.write(|e| e.end_composition())?;
            }

            let expected = if replacement.is_empty() {
                "AZ"
            } else {
                original
            };
            assert_eq!(name.text(), expected);
            assert_eq!(doc.read(move |e| e.text(0..caret + 1))?, expected);
            assert_eq!(doc.read(|e| e.selection())?, caret..caret);
            name.with_field_mut(|f| {
                assert!(!f.input.has_active_preedit());
                assert_eq!(f.input.undo(), replacement.is_empty());
            });
            assert_eq!(name.text(), original);
        }
    }
    Ok(())
}

/// Reentrant callbacks can revise the retained widget before a native write
/// lock returns. The earlier snapshot must never overwrite that newer edit.
#[test]
fn tsf_service_rejects_invalid_writes_and_preserves_a_reentrant_edit() -> Result<(), Box<dyn Error>>
{
    let (row, name, _fonts) = focused_row();
    let original = "🌲 Forest";
    name.with_field_mut(|f| f.input.set_text_and_reset_history(original.into()));
    let doc = Document::attach(&row.editing().unwrap())?;
    assert!(doc.read(|edit| edit.replace(3..9, "x")).is_err());
    assert!(doc.write(|edit| edit.replace(1..2, "x")).is_err());
    assert_eq!(name.text(), original);

    let concurrent = name.clone();
    let result = doc.write(move |edit| {
        edit.replace(3..9, "stale")?;
        concurrent.with_field_mut(|f| f.input.set_text_and_reset_history("newer value".into()));
        edit.text(0..2)
    });
    assert!(result.is_err());
    assert_eq!(name.text(), "newer value");
    assert!(doc.field_changed().is_err());
    assert!(doc.read(|e| e.text(0..2)).is_err());
    drop(doc);
    let next = Document::attach(&row.editing().unwrap())?;
    next.write(|e| e.replace(0..5, "fresh"))?;
    assert_eq!(name.text(), "fresh value");
    Ok(())
}

#[test]
fn tsf_service_switches_from_name_to_time() -> Result<(), Box<dyn Error>> {
    let (mut row, _name, _fonts) = focused_row();
    let offered = row.editing().unwrap();
    drop(Document::attach(&offered)?);
    assert!(row.advance_focus_within(false));
    let time = row.editing().unwrap();
    drop(Document::attach(&time)?);
    assert!(Document::attach(&offered).is_err());
    Ok(())
}

#[test]
fn legacy_processor_reads_bounded_context_and_the_painted_composition_character()
-> Result<(), Box<dyn Error>> {
    let (mut row, name, fonts) = focused_row();
    let words = format!("{}森{}", "a".repeat(30), "b".repeat(30));
    name.with_field_mut(|f| {
        f.input.set_text_and_reset_history(words);
        f.input.set_selection(30, 33);
    });
    draw(&mut row, &fonts);
    let doc = Document::attach(&row.editing().unwrap())?;
    // The selection has one UTF-16 unit. The feed carries twenty on each side.
    assert_eq!(doc.document_feed_size() - doc.reconversion_size(), 40 * 2);
    assert!(doc.character_position(1).is_none());
    doc.write(|e| e.start_composition(30..31))?;
    draw(&mut row, &fonts);
    assert_eq!(doc.reconversion_size(), 0);
    let (rect, _) = doc.read(|e| e.bounds(30..31))?;
    assert_eq!(
        doc.character_position(0),
        Some((rect.left, rect.top, rect.bottom.abs_diff(rect.top)))
    );
    assert!(doc.character_position(1).is_none());
    doc.write(|e| e.end_composition())?;
    Ok(())
}

#[test]
fn tsf_service_can_confirm_one_character_while_composing_the_next() -> Result<(), Box<dyn Error>> {
    let (row, name, _) = focused_row();
    name.with_field_mut(|f| f.input.set_text_and_reset_history("A".into()));
    let doc = Document::attach(&row.editing().unwrap())?;
    doc.write(|e| {
        e.start_composition(1..1)?;
        e.replace(1..1, "東京")
    })?;
    assert_eq!(name.text(), "A");
    doc.write(|e| e.move_composition_start(2))?;
    assert_eq!(name.text(), "A東");
    assert_eq!(doc.read(|e| e.text(0..3))?, "A東京");
    doc.write(|e| {
        e.replace(2..3, "")?;
        e.end_composition()
    })?;
    assert_eq!(name.text(), "A東");
    name.with_field_mut(|f| assert!(f.input.undo()));
    assert_eq!(name.text(), "A");
    Ok(())
}

/// A processor can refine a reading, append a combining mark to the preceding
/// committed scalar, or preserve literal spaces. Use real ACP edits here:
/// ordinary widget typing goes through a different editing path.
#[test]
fn tsf_service_refines_readings_and_partial_graphemes() -> Result<(), Box<dyn Error>> {
    let (row, name, _) = focused_row();
    for (before, after, reading, converted) in [
        ("🌲", "文", "ni", "你"),
        ("한", "국", "ㄴ", "나"),
        ("क़", "", "्", "्र"),
        ("\u{00a0}", "", "வ", "வே"),
        ("Việt ", " Nam", "a", "ă"),
        ("س", "م", "ل", "لَ"),
    ] {
        let initial = format!("{before}{after}");
        name.with_field_mut(|f| f.input.set_text_and_reset_history(initial.clone()));
        let doc = Document::attach(&row.editing().unwrap())?;
        let start = before.encode_utf16().count() as i32;
        let reading_end = start + reading.encode_utf16().count() as i32;
        let end = start + converted.encode_utf16().count() as i32;
        doc.write(move |e| {
            e.start_composition(start..start)?;
            e.replace(start..start, reading)?;
            e.set_caret(reading_end)
        })?;
        doc.write(move |e| {
            e.replace(start..reading_end, converted)?;
            e.set_caret(end)
        })?;
        assert_eq!(name.text(), initial);
        let expected = format!("{before}{converted}{after}");
        let limit = expected.encode_utf16().count() as i32;
        assert_eq!(doc.read(move |e| e.text(0..limit))?, expected);
        doc.write(|e| e.end_composition())?;
        assert_eq!(name.text(), expected);
        assert_eq!(doc.read(|e| e.selection())?, end..end);
    }
    Ok(())
}

/// Windows voice typing can erase its provisional command and the preceding
/// committed word in the same grant. The latter is a real deletion even when
/// the composition ends empty.
#[test]
fn tsf_service_can_delete_text_before_its_mark() -> Result<(), Box<dyn Error>> {
    let (row, name, _) = focused_row();
    name.with_field_mut(|f| f.input.set_text_and_reset_history("text".into()));
    let doc = Document::attach(&row.editing().unwrap())?;
    doc.write(|e| {
        e.start_composition(4..4)?;
        e.replace(4..4, " delete that ")?;
        e.set_caret(17)
    })?;
    assert_eq!(name.text(), "text");
    doc.write(|e| {
        e.replace(4..17, "")?;
        // ITfRange refuses a write outside a live composition. Release the
        // empty mark before deleting the preceding word in this same grant.
        e.end_composition()?;
        e.replace(0..4, "")?;
        e.set_caret(0)
    })?;
    assert_eq!(name.text(), "");
    assert_eq!(doc.read(|e| e.selection())?, 0..0);
    name.with_field_mut(|f| assert!(f.input.undo()));
    assert_eq!(name.text(), "text");
    Ok(())
}

/// A service can insert its candidate before it asks Windows to mark that
/// range. Its offsets address the document *after* replacement in this grant.
#[test]
fn tsf_service_can_mark_newly_inserted_text_then_cancel() -> Result<(), Box<dyn Error>> {
    let (row, name, _) = focused_row();
    for (original, selected, expected) in [("🌲", 2..2, "🌲"), ("🌲森Z", 2..3, "🌲Z")] {
        name.with_field_mut(|f| f.input.set_text_and_reset_history(original.into()));
        let doc = Document::attach(&row.editing().unwrap())?;
        doc.write(move |e| {
            e.replace(selected, "かな")?;
            e.start_composition(2..4)
        })?;
        assert_eq!(name.text(), original);
        name.with_field_mut(|f| assert!(f.input.has_active_preedit()));
        doc.write(|e| {
            e.replace(2..4, "")?;
            e.end_composition()
        })?;
        assert_eq!(name.text(), expected);
        name.with_field_mut(|f| assert_eq!(f.input.undo(), original != expected));
        assert_eq!(name.text(), original);
    }
    Ok(())
}

/// Independent WM_CHAR messages carry UTF-16, with no keyboard shortcut to
/// dispatch. A partial scalar belongs to one field at one insertion point.
#[test]
fn tsf_standalone_characters_obey_focus_and_never_expose_private_text() -> Result<(), Box<dyn Error>>
{
    let (mut row, name, _) = focused_row();
    name.with_field_mut(|f| f.input.set_text_and_reset_history("XY".into()));
    let doc = Document::attach(&row.editing().unwrap())?;
    for unit in "森🌲".encode_utf16() {
        doc.character(unit)?;
    }
    assert_eq!(name.text(), "XY森🌲");
    doc.character(0xd83c)?;
    name.with_field_mut(|f| f.input.set_caret(0, false));
    doc.character(0xdf32)?;
    doc.character(13)?;
    assert_eq!(name.text(), "XY森🌲");
    doc.character(0xd83c)?;
    assert!(row.clear_focus());
    assert!(doc.character(0xdf32).is_err());
    assert!(row.focus_first());
    if row.editing().is_none() {
        assert!(row.advance_focus_within(false));
    }
    name.with_field_mut(|f| f.input.set_secret(true));
    let private = Document::attach(&row.editing().unwrap())?;
    private.character(0xdf32)?;
    private.character(u16::from(b'A'))?;
    assert!(name.text().contains('A'));
    assert!(private.read(|e| e.text(0..0))?.is_empty());
    assert!(private.query_insert(0..0, 1).is_err());
    Ok(())
}

/// A presentation change can invalidate a marked field while its focus token
/// is still live. The old store must reject writes, and releasing it must
/// leave the field ready to publish a redacted replacement document.
#[test]
fn tsf_private_field_can_reattach_after_invalidating_a_mark() -> Result<(), Box<dyn Error>> {
    let (row, name, _) = focused_row();
    name.with_field_mut(|f| f.input.set_text_and_reset_history("A".into()));
    let doc = Document::attach(&row.editing().unwrap())?;
    doc.write(|e| {
        e.start_composition(1..1)?;
        e.replace(1..1, "森")
    })?;
    name.with_field_mut(|f| f.input.set_secret(true));
    assert!(doc.write(|e| e.replace(0..1, "stale")).is_err());
    drop(doc);
    let doc = Document::attach(&row.editing().unwrap())?;
    assert_eq!(doc.read(|e| e.input_scope())?, IS_PRIVATE);
    assert_eq!(doc.keyboard_compartments()?, [1, 1]);
    assert!(doc.read(|e| e.text(0..0))?.is_empty());
    assert_eq!(name.text(), "A");
    Ok(())
}
