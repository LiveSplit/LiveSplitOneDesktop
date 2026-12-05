//! Windows/Linux editing behavior through complete key events before translation.
//!
//! Fixtures have no clipboard or window. Assertions pin observable editing,
//! focus, preedit and redraw results rather than a keymap's internal structure.

use crate::{
    interaction::events::{
        ElementState, Key, KeyEvent, KeyLocation, ModifiersState, NamedKey, PhysicalKey,
    },
    text::{
        editor::{
            TextInputController, TextInputField,
            controller::fixtures::{controller_without_clipboard, layout},
        },
        words::platform_policy::POLICY,
    },
};
use std::slice;

fn controller(modifiers: ModifiersState) -> TextInputController {
    let mut controller = controller_without_clipboard();
    controller.handle_modifiers_changed(modifiers);
    controller
}

fn key(logical_key: Key) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        key_without_modifiers: logical_key.clone(),
        logical_key,
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text_with_all_modifiers: None,
    }
}

#[test]
fn character_word_and_selection_navigation_use_existing_modifiers() {
    for (text, anchor, caret, modifiers, named, target, expected_anchor) in [
        (
            "abé中cd",
            4,
            4,
            ModifiersState::empty(),
            NamedKey::ArrowLeft,
            2,
            2,
        ),
        (
            "abé中cd",
            4,
            4,
            ModifiersState::empty(),
            NamedKey::ArrowRight,
            7,
            7,
        ),
        (
            "abé中cd",
            2,
            7,
            ModifiersState::empty(),
            NamedKey::ArrowLeft,
            2,
            2,
        ),
        (
            "abé中cd",
            7,
            2,
            ModifiersState::empty(),
            NamedKey::ArrowRight,
            7,
            7,
        ),
        (
            "abé中cd",
            2,
            7,
            ModifiersState::SHIFT,
            NamedKey::ArrowLeft,
            4,
            2,
        ),
        (
            "alpha beta",
            8,
            8,
            ModifiersState::CONTROL,
            NamedKey::ArrowLeft,
            6,
            6,
        ),
        (
            "alpha beta",
            8,
            8,
            ModifiersState::CONTROL | ModifiersState::SHIFT,
            NamedKey::ArrowRight,
            10,
            8,
        ),
    ] {
        let mut input = TextInputField::new((), text.into(), false);
        input.input.set_selection(anchor, caret);
        assert!(controller(modifiers).handle_keyboard_input(
            slice::from_mut(&mut input),
            &[],
            &key(Key::Named(named))
        ));
        assert_eq!(input.input.display_caret(), Some(target));
        assert_eq!(input.input.anchor(), expected_anchor);
    }
}

#[test]
fn deletion_keeps_selection_and_undo_contracts_at_boundaries() {
    for (modifiers, named, expected) in [
        (ModifiersState::empty(), NamedKey::Backspace, "alpha bta"),
        (ModifiersState::empty(), NamedKey::Delete, "alpha bea"),
        (ModifiersState::CONTROL, NamedKey::Backspace, "alpha ta"),
        (ModifiersState::CONTROL, NamedKey::Delete, "alpha be"),
    ] {
        let mut field = TextInputField::new((), "alpha beta".into(), false);
        field.input.set_caret(8, false);
        assert!(controller(modifiers).handle_keyboard_input(
            slice::from_mut(&mut field),
            &[],
            &key(Key::Named(named))
        ));
        assert_eq!(field.input.text(), expected);
        assert!(field.input.undo());
        assert_eq!(field.input.text(), "alpha beta");
        field.input.set_selection(6, 10);
        assert!(controller(modifiers).handle_keyboard_input(
            slice::from_mut(&mut field),
            &[],
            &key(Key::Named(named))
        ));
        assert_eq!(field.input.text(), "alpha ");
    }

    let mut field = TextInputField::new((), String::new(), false);

    for named in [
        NamedKey::Backspace,
        NamedKey::Delete,
        NamedKey::ArrowLeft,
        NamedKey::ArrowRight,
    ] {
        assert!(controller(ModifiersState::empty()).handle_keyboard_input(
            slice::from_mut(&mut field),
            &[],
            &key(Key::Named(named))
        ));
        assert!(!field.input.undo());
    }
}

#[test]
fn shortcuts_return_without_inserting_their_event_text() {
    let mut field = TextInputField::new((), "original".into(), false);

    for shortcut in ["c", "x", "v"] {
        let mut event = key(Key::Character(shortcut.into()));
        event.text = Some("must not insert".into());
        field.input.select_all();
        assert!(!controller(ModifiersState::CONTROL).handle_keyboard_input(
            slice::from_mut(&mut field),
            &[],
            &event
        ));
        assert_eq!(field.input.text(), "original");
    }

    for (shortcut, shift) in [("z", true), ("y", false), ("Y", true)] {
        field.input.set_text_and_reset_history("original".into());
        field.input.insert_text(" edit");
        assert!(field.input.undo());
        let modifiers = ModifiersState::CONTROL
            | if shift {
                ModifiersState::SHIFT
            } else {
                ModifiersState::empty()
            };
        assert!(controller(modifiers).handle_keyboard_input(
            slice::from_mut(&mut field),
            &[],
            &key(Key::Character(shortcut.into()))
        ));
        assert_eq!(field.input.text(), "original edit");
    }

    field.input.set_text_and_reset_history(String::new());
    assert!(controller(ModifiersState::CONTROL).handle_keyboard_input(
        slice::from_mut(&mut field),
        &[],
        &key(Key::Character("a".into()))
    ));
}

#[test]
fn focus_traversal_and_multiline_return_keep_their_selection_rules() {
    let mut fields = [
        TextInputField::new((), "first".into(), false),
        TextInputField::new((), "second".into(), false),
    ];
    let mut control = controller(ModifiersState::SHIFT);
    assert!(control.handle_keyboard_input(&mut fields, &[], &key(Key::Named(NamedKey::Tab))));
    assert_eq!(control.focused_field(), Some(1));
    assert_eq!(fields[1].input.selected_text().as_deref(), Some("second"));
    control.set_focused_field(&mut fields, None);
    assert!(control.handle_keyboard_input(&mut fields, &[], &key(Key::Named(NamedKey::Tab))));
    assert_eq!(control.focused_field(), Some(0));
    assert!(control.handle_keyboard_input(&mut fields, &[], &key(Key::Named(NamedKey::Enter))));
    assert_eq!(control.focused_field(), Some(1));
    assert!(!fields[1].input.has_selection());

    let mut field = TextInputField::new((), "ab".into(), true);
    field.input.set_caret(1, false);
    assert!(controller(ModifiersState::empty()).handle_keyboard_input(
        slice::from_mut(&mut field),
        &[],
        &key(Key::Named(NamedKey::Enter))
    ));
    assert_eq!(field.input.text(), "a\nb");
}

#[test]
fn navigation_with_extra_modifiers_leaves_the_caret_alone() {
    // Chromium binds arrows with Control and Shift only; Alt or the logo key
    // on top leaves the chord unbound instead of moving by word.
    for modifiers in [
        ModifiersState::CONTROL | ModifiersState::ALT | ModifiersState::META,
        ModifiersState::META,
        ModifiersState::ALT,
    ] {
        let mut input = TextInputField::new((), "alpha beta".into(), false);
        input.input.set_caret(8, false);
        assert!(!controller(modifiers).handle_keyboard_input(
            slice::from_mut(&mut input),
            &[],
            &key(Key::Named(NamedKey::ArrowLeft))
        ));
        assert_eq!(input.input.display_caret(), Some(8), "{modifiers:?}");
    }
}

#[test]
fn home_and_end_reach_the_line_and_with_control_the_fields_ends() {
    let mut field = TextInputField::new((), "first\nsecond\nthird".into(), true);
    let layouts = [layout(&mut field.input)];

    for (modifiers, named, target) in [
        (ModifiersState::empty(), NamedKey::Home, 6),
        (ModifiersState::empty(), NamedKey::End, 12),
        (ModifiersState::CONTROL, NamedKey::Home, 0),
        (ModifiersState::CONTROL, NamedKey::End, 18),
    ] {
        field.input.set_caret(8, false);
        assert!(controller(modifiers).handle_keyboard_input(
            slice::from_mut(&mut field),
            &layouts,
            &key(Key::Named(named))
        ));
        assert_eq!(
            field.input.display_caret(),
            Some(target),
            "{modifiers:?} {named:?}"
        );
    }
}

#[test]
fn paragraph_and_page_keys_move_the_caret_in_a_field() {
    let mut field = TextInputField::new(
        (),
        "first
second
third"
            .into(),
        true,
    );
    let layouts = [layout(&mut field.input)];

    // Ctrl+Up/Down move line by line, keeping the column, into the adjacent
    // paragraph. Each paragraph is one line here, so they land where plain
    // Up/Down do, in "first" and "third" rather than at "second"'s ends.
    for named in [NamedKey::ArrowDown, NamedKey::ArrowUp] {
        let caret_after = |field: &mut TextInputField<()>, modifiers| {
            field.input.set_caret(8, false);
            assert!(controller(modifiers).handle_keyboard_input(
                slice::from_mut(field),
                &layouts,
                &key(Key::Named(named))
            ));
            field.input.display_caret().unwrap()
        };
        let by_line = caret_after(&mut field, ModifiersState::empty());
        let by_paragraph = caret_after(&mut field, ModifiersState::CONTROL);
        assert_eq!(by_paragraph, by_line, "{named:?}");
        assert!(
            !(6..=12).contains(&by_paragraph),
            "{named:?} leaves the paragraph"
        );
    }

    // A single-line field's page is the whole field. At its end, PageDown
    // changes nothing, so an enclosing scroller may still act on the key.
    let mut field = TextInputField::new((), "alpha beta".into(), false);
    let layouts = [layout(&mut field.input)];
    field.input.set_caret(3, false);
    let page = |field: &mut TextInputField<()>, modifiers, named| {
        controller(modifiers).handle_keyboard_input(
            slice::from_mut(field),
            &layouts,
            &key(Key::Named(named)),
        )
    };
    assert!(page(
        &mut field,
        ModifiersState::empty(),
        NamedKey::PageDown
    ));
    assert_eq!(field.input.display_caret(), Some(10));
    assert!(!page(
        &mut field,
        ModifiersState::empty(),
        NamedKey::PageDown
    ));
    assert!(page(&mut field, ModifiersState::SHIFT, NamedKey::PageUp));
    assert_eq!(field.input.selection_range(), 0..10);
}

#[track_caller]
fn press(field: &mut TextInputField<()>, modifiers: ModifiersState, named: NamedKey) -> bool {
    let layouts = [layout(&mut field.input)];
    controller(modifiers).handle_keyboard_input(
        slice::from_mut(field),
        &layouts,
        &key(Key::Named(named)),
    )
}

#[test]
fn up_and_down_past_the_first_and_last_lines_reach_the_texts_ends() {
    let (none, shift) = (ModifiersState::empty(), ModifiersState::SHIFT);

    // A single-line field has only one line.
    let mut field = TextInputField::new((), "abcd".into(), false);
    field.input.set_caret(2, false);
    assert!(press(&mut field, none, NamedKey::ArrowUp));
    assert_eq!(field.input.display_caret(), Some(0));
    assert!(
        !press(&mut field, none, NamedKey::ArrowUp),
        "already at the start"
    );
    assert!(press(&mut field, none, NamedKey::ArrowDown));
    assert_eq!(field.input.display_caret(), Some(4));
    field.input.set_caret(2, false);
    assert!(press(&mut field, shift, NamedKey::ArrowUp));
    assert_eq!(
        (field.input.anchor(), field.input.display_caret()),
        (2, Some(0))
    );

    // The first and last lines of a multiline field.
    let mut field = TextInputField::new(
        (),
        "first
second
third"
            .into(),
        true,
    );
    field.input.set_caret(2, false);
    assert!(press(&mut field, none, NamedKey::ArrowUp));
    assert_eq!(field.input.display_caret(), Some(0));
    field.input.set_caret(15, false);
    assert!(press(&mut field, none, NamedKey::ArrowDown));
    assert_eq!(field.input.display_caret(), Some(18));
}

#[test]
fn reaching_an_end_keeps_the_column_for_the_way_back() {
    // From the long first line's sixth character, Up reaches the start;
    // Down then returns to that column, which the short second line clamps
    // to its end, rather than to the start's column.
    let mut field = TextInputField::new(
        (),
        "abcdefgh
ab
abcdefgh"
            .into(),
        true,
    );
    field.input.set_caret(6, false);
    assert!(press(
        &mut field,
        ModifiersState::empty(),
        NamedKey::ArrowUp
    ));
    assert_eq!(field.input.display_caret(), Some(0));
    assert!(press(
        &mut field,
        ModifiersState::empty(),
        NamedKey::ArrowDown
    ));
    assert_eq!(field.input.display_caret(), Some(11));
    assert!(press(
        &mut field,
        ModifiersState::empty(),
        NamedKey::ArrowDown
    ));
    assert_eq!(field.input.display_caret(), Some(18));
}

#[test]
fn the_end_of_a_soft_wrapped_line_stays_on_that_line() {
    use crate::graphics::{Point, text::Affinity};

    // One long word wraps mid-word, so the first line ends exactly where the
    // second starts: one offset, two caret positions.
    let mut field = TextInputField::new((), "x".repeat(200), true);
    let none = ModifiersState::empty();
    field.input.set_caret(0, false);
    let first_line = layout(&mut field.input)
        .caret_rect(&field.input)
        .expect("a focused field has a caret");

    assert!(press(&mut field, none, NamedKey::End));
    let wrap = field.input.display_caret().expect("a caret");
    assert!(wrap > 0 && wrap < 200, "the value wraps");
    assert_eq!(field.input.caret_affinity(), Affinity::Upstream);
    let caret = layout(&mut field.input).caret_rect(&field.input).unwrap();
    assert_eq!(caret.top, first_line.top, "End stays on the first line");
    assert!(caret.left > first_line.left);

    // Home and Down start from the first line, not the second.
    assert!(press(&mut field, none, NamedKey::Home));
    assert_eq!(field.input.display_caret(), Some(0));
    assert!(press(&mut field, none, NamedKey::End));
    assert!(press(&mut field, none, NamedKey::ArrowDown));
    let below = field.input.display_caret().unwrap();
    assert!(
        below > wrap && below <= 2 * wrap,
        "Down reaches the second line"
    );

    // Clicking right of the first line's end puts the caret there too.
    field.input.set_caret(0, false);
    let layout = layout(&mut field.input);
    let hit = layout.hit_test(
        &field.input,
        Point::new(first_line.left + 1000.0, first_line.center_y()),
    );
    assert_eq!((hit.text_index, hit.affinity), (wrap, Affinity::Upstream));
}

#[test]
fn a_line_wrapped_at_a_space_ends_after_it_as_a_click_past_it_does() {
    use crate::graphics::{Point, text::Affinity};

    // Words wrap at their spaces, which stay at the end of each line.
    let text = "abcd ".repeat(30);
    let mut field = TextInputField::new((), text.clone(), true);
    let none = ModifiersState::empty();
    field.input.set_caret(0, false);
    let first_line = layout(&mut field.input).caret_rect(&field.input).unwrap();

    // End stops after the space, still drawn on the first line, so typing
    // there continues the next line's word as in Chromium's editors.
    assert!(press(&mut field, none, NamedKey::End));
    let end = field.input.display_caret().unwrap();
    assert!(end > 0 && end < text.len(), "the value wraps");
    assert_eq!(&text[end - 1..end], " ", "after the wrapping space");
    assert_eq!(field.input.caret_affinity(), Affinity::Upstream);
    let caret = layout(&mut field.input).caret_rect(&field.input).unwrap();
    assert_eq!(caret.top, first_line.top);

    // Home from there returns to this line's start, not the next line's.
    assert!(press(&mut field, none, NamedKey::Home));
    assert_eq!(field.input.display_caret(), Some(0));

    // A click right of the line's end lands in the same place.
    let layout = layout(&mut field.input);
    let hit = layout.hit_test(
        &field.input,
        Point::new(first_line.left + 1000.0, first_line.center_y()),
    );
    assert_eq!((hit.text_index, hit.affinity), (end, Affinity::Upstream));
}

#[test]
fn a_caret_after_hanging_spaces_stays_inside_the_field() {
    use crate::graphics::text::Affinity;

    // Far more spaces than fit hang past the first line's end instead of
    // wrapping; the caret after them is kept inside the text box.
    let text = format!("abcd{}efgh", " ".repeat(200));
    let mut field = TextInputField::new((), text, true);
    field.input.set_caret(0, false);
    let start = layout(&mut field.input).caret_rect(&field.input).unwrap();
    assert!(press(&mut field, ModifiersState::empty(), NamedKey::End));
    assert_eq!(field.input.display_caret(), Some(204));
    assert_eq!(field.input.caret_affinity(), Affinity::Upstream);
    let layout = layout(&mut field.input);
    let caret = layout.caret_rect(&field.input).unwrap();
    assert_eq!(caret.top, start.top, "on the first line");
    assert!(caret.right <= layout.text_bounds().right + 0.01);
}

#[test]
fn a_composition_places_its_caret_without_the_earlier_wrap_side() {
    use crate::graphics::text::Affinity;

    // End leaves the caret upstream at a mid-word wrap; a composition then
    // moves the caret through new text, which that side does not describe.
    let mut field = TextInputField::new((), "x".repeat(200), true);
    field.input.set_caret(0, false);
    assert!(press(&mut field, ModifiersState::empty(), NamedKey::End));
    assert_eq!(field.input.caret_affinity(), Affinity::Upstream);
    field.input.set_preferred_x(Some(50.0));

    field.input.set_preedit("yy".into(), Some((1, 1)));
    assert_eq!(field.input.caret_affinity(), Affinity::Downstream);
    assert_eq!(field.input.preferred_x(), None);
}

#[test]
fn a_caret_after_a_line_of_only_spaces_stays_inside_the_field() {
    // Skia measures a line of nothing but whitespace with the whitespace.
    // The caret after such a line's spaces is still kept inside the field.
    let mut field = TextInputField::new((), " ".repeat(200), true);
    field.input.set_caret(0, false);
    assert!(press(&mut field, ModifiersState::empty(), NamedKey::End));
    let layout = layout(&mut field.input);
    let caret = layout.caret_rect(&field.input).unwrap();
    assert!(
        caret.right <= layout.text_bounds().right + 0.01,
        "{caret:?}"
    );
}

#[test]
fn paragraph_movement_crosses_all_lines_of_a_wrapped_paragraph() {
    let control = ModifiersState::CONTROL;
    let long = "x".repeat(200);
    let mut field = TextInputField::new(
        (),
        format!(
            "{long}
next"
        ),
        true,
    );

    // From the start of a paragraph wrapped over several lines, Ctrl+Down
    // reaches the next paragraph at the same column, its start.
    field.input.set_caret(0, false);
    assert!(press(&mut field, control, NamedKey::ArrowDown));
    assert_eq!(field.input.display_caret(), Some(201));

    // In the last paragraph it reaches the text's end; Ctrl+Up from there
    // reaches the first paragraph's last line.
    assert!(press(&mut field, control, NamedKey::ArrowDown));
    assert_eq!(field.input.display_caret(), Some(205));
    assert!(press(&mut field, control, NamedKey::ArrowUp));
    let caret = field.input.display_caret().unwrap();
    assert!(
        caret > 100 && caret < 200,
        "the first paragraph's last line"
    );
}

#[test]
fn the_empty_line_after_a_final_line_break_is_a_line_of_its_own() {
    let (control, shift) = (ModifiersState::CONTROL, ModifiersState::SHIFT);

    // At the end, after the final line break, the caret is on the empty last
    // line: Ctrl+Up reaches the previous paragraph, not the one before it.
    let mut field = TextInputField::new((), "a\nb\n".into(), true);
    field.input.set_caret(4, false);
    assert!(press(&mut field, control, NamedKey::ArrowUp));
    assert_eq!(field.input.display_caret(), Some(2));

    field.input.set_caret(4, false);
    assert!(press(&mut field, control | shift, NamedKey::ArrowUp));
    assert_eq!(
        (field.input.anchor(), field.input.display_caret()),
        (4, Some(2))
    );

    // Up from there goes to the line above, and Down from "b" to the end.
    field.input.set_caret(4, false);
    assert!(press(
        &mut field,
        ModifiersState::empty(),
        NamedKey::ArrowUp
    ));
    assert_eq!(field.input.display_caret(), Some(2));
    assert!(press(
        &mut field,
        ModifiersState::empty(),
        NamedKey::ArrowDown
    ));
    assert_eq!(field.input.display_caret(), Some(4));
}

#[test]
fn a_masked_value_moves_by_the_lines_its_mask_wraps_into() {
    let (none, control, shift) = (
        ModifiersState::empty(),
        ModifiersState::CONTROL,
        ModifiersState::SHIFT,
    );

    for text in [
        "x".repeat(200),
        format!("{}\n{}", "x".repeat(100), "x".repeat(99)),
    ] {
        let mut field = TextInputField::new((), text.clone(), true);
        field.input.set_secret(true);

        // Down steps through the wrapped mask one line at a time.
        field.input.set_caret(0, false);
        assert!(press(&mut field, none, NamedKey::ArrowDown));
        let first = field.input.display_caret().unwrap();
        assert!(first > 0 && first < text.len(), "{first}");
        assert!(press(&mut field, none, NamedKey::ArrowDown));
        assert!(field.input.display_caret().unwrap() > first);

        // The mask hides line breaks, so the whole value is one paragraph.
        field.input.set_caret(0, false);
        assert!(press(&mut field, control, NamedKey::ArrowDown));
        assert_eq!(field.input.display_caret(), Some(text.len()));
        field.input.set_caret(0, false);
        assert!(press(&mut field, control | shift, NamedKey::ArrowDown));
        assert_eq!(
            (field.input.anchor(), field.input.display_caret()),
            (0, Some(text.len()))
        );
    }
}

#[test]
fn vertical_movement_distinguishes_crlf_from_a_unicode_line_separator() {
    let (none, shift) = (ModifiersState::empty(), ModifiersState::SHIFT);

    // CRLF opens a new line. Chrome's textarea paints U+2028 inline like
    // a space, so Up from that single physical line goes to the field start.
    for (text, previous) in [
        ("a\r\nb\r\n", 3),
        ("a\u{2028}b\u{2028}", 0),
        ("a\u{b}b\u{b}", 0),
        ("a\u{c}b\u{c}", 0),
        ("a\u{85}b\u{85}", 0),
    ] {
        let mut field = TextInputField::new((), text.into(), true);
        field.input.set_caret(text.len(), false);
        assert!(press(&mut field, none, NamedKey::ArrowUp), "{text:?}");
        assert_eq!(field.input.display_caret(), Some(previous), "{text:?}");
    }

    // Home on the empty line after the final break stays there, with or
    // without Shift, and End on the line before it stops before the break.
    let mut field = TextInputField::new((), "a\nb\n".into(), true);
    field.input.set_caret(4, false);
    press(&mut field, none, NamedKey::Home);
    assert_eq!(field.input.display_caret(), Some(4));
    press(&mut field, shift, NamedKey::Home);
    assert_eq!(field.input.selection_range(), 4..4);
    field.input.set_caret(2, false);
    assert!(press(&mut field, none, NamedKey::End));
    assert_eq!(field.input.display_caret(), Some(3));
}

#[test]
fn a_masked_line_break_at_a_soft_wrap_breaks_nothing() {
    use crate::graphics::text::Affinity;

    // The mask draws the value's line break as a circle. Where that circle
    // ends the first wrapped line, End stays on that line, and Home and Down
    // start from it, as for any other character there.
    let none = ModifiersState::empty();
    let first_line_end = |text: String| {
        let mut field = TextInputField::new((), text, true);
        field.input.set_secret(true);
        field.input.set_caret(0, false);
        assert!(press(&mut field, none, NamedKey::End));
        field.input.display_caret().unwrap()
    };
    let probe = first_line_end("x".repeat(400));
    let text = format!("{}\n{}", "x".repeat(probe - 1), "x".repeat(400));
    assert_eq!(
        first_line_end(text.clone()),
        probe,
        "the circles wrap alike"
    );
    let mut field = TextInputField::new((), text, true);
    field.input.set_secret(true);
    field.input.set_caret(0, false);
    let first_line = layout(&mut field.input).caret_rect(&field.input).unwrap();
    assert!(press(&mut field, none, NamedKey::End));
    assert_eq!(
        (field.input.display_caret(), field.input.caret_affinity()),
        (Some(probe), Affinity::Upstream)
    );
    let end = layout(&mut field.input).caret_rect(&field.input).unwrap();
    assert_eq!(end.top, first_line.top, "drawn on the first line");

    assert!(press(&mut field, none, NamedKey::Home));
    assert_eq!(field.input.display_caret(), Some(0));
    assert!(press(&mut field, none, NamedKey::End));
    assert!(press(&mut field, none, NamedKey::ArrowDown));
    let below = field.input.display_caret().unwrap();
    assert!(
        below > probe && below <= 2 * probe + 1,
        "the second line: {below}"
    );
}

#[test]
fn paging_from_a_selection_starts_at_its_edge_in_that_direction() {
    let mut field = TextInputField::new(
        (),
        "a
b
c
d
e
f
g
h"
        .into(),
        true,
    );

    // A selection from the first line to the sixth: PageUp starts at its
    // start, on the first line, so it reaches the text's start rather than
    // a line above the sixth.
    field.input.set_selection(0, 10);
    assert!(press(&mut field, ModifiersState::empty(), NamedKey::PageUp));
    assert_eq!(field.input.selection_range(), 0..0);

    // PageDown starts at its end, below the first line.
    field.input.set_selection(10, 0);
    assert!(press(
        &mut field,
        ModifiersState::empty(),
        NamedKey::PageDown
    ));
    assert!(field.input.display_caret() > Some(10));
}

#[test]
fn visual_line_boundaries_without_a_layout_do_not_become_document_moves() {
    let mut field = TextInputField::new((), "first\nsecond\nthird".into(), true);

    for named in [
        NamedKey::Home,
        NamedKey::End,
        NamedKey::ArrowUp,
        NamedKey::ArrowDown,
    ] {
        field.input.set_caret(8, false);
        assert!(!controller(ModifiersState::empty()).handle_keyboard_input(
            slice::from_mut(&mut field),
            &[],
            &key(Key::Named(named))
        ));
        assert_eq!(field.input.display_caret(), Some(8));
    }
}

#[test]
fn composition_release_and_text_fallback_keep_current_admission_rules() {
    let mut field = TextInputField::new((), "original".into(), false);
    let mut control = controller(ModifiersState::empty());
    field.input.set_preedit("한".into(), Some((0, 0)));
    assert!(!control.handle_keyboard_input(
        slice::from_mut(&mut field),
        &[],
        &key(Key::Named(NamedKey::ArrowLeft))
    ));
    assert!(field.input.has_active_preedit());
    assert!(control.handle_keyboard_input(
        slice::from_mut(&mut field),
        &[],
        &key(Key::Named(NamedKey::Escape))
    ));
    assert!(!field.input.has_active_preedit());
    assert_eq!(control.focused_field(), Some(0));
    assert!(control.handle_keyboard_input(
        slice::from_mut(&mut field),
        &[],
        &key(Key::Named(NamedKey::Escape))
    ));
    assert_eq!(control.focused_field(), None);

    control.set_focused_field(slice::from_mut(&mut field), Some(0));
    let mut event = key(Key::Character("é中".into()));
    event.text = Some("é中".into());
    event.state = ElementState::Released;
    assert!(!control.handle_keyboard_input(slice::from_mut(&mut field), &[], &event));
    event.state = ElementState::Pressed;
    assert!(control.handle_keyboard_input(slice::from_mut(&mut field), &[], &event));
    assert_eq!(field.input.text(), "originalé中");
    event.text = Some("\r\n\t".into());
    assert!(!control.handle_keyboard_input(slice::from_mut(&mut field), &[], &event));
}

#[test]
fn word_movement_starts_from_the_focus_of_a_selection() {
    // "beta" selected in both directions. Character arrows collapse a range to
    // its edge; word arrows continue from the focus instead, as in Blink.
    let text = "alpha beta gamma";
    let word_right_from_beta = if POLICY.skip_spaces_forward { 11 } else { 16 };

    for (anchor, focus, named, target) in [
        (6, 10, NamedKey::ArrowRight, word_right_from_beta),
        (10, 6, NamedKey::ArrowLeft, 0),
        (6, 10, NamedKey::ArrowLeft, 6),
    ] {
        let mut field = TextInputField::new((), text.into(), false);
        field.input.set_selection(anchor, focus);
        assert!(controller(ModifiersState::CONTROL).handle_keyboard_input(
            slice::from_mut(&mut field),
            &[],
            &key(Key::Named(named))
        ));
        assert_eq!(field.input.selection_range(), target..target);
    }
}

#[test]
fn word_deletion_removes_what_word_movement_would_cross() {
    // Windows deletes the word with its following space, like Ctrl+Shift+Right
    // would select; other platforms stop at the word's end.
    let remaining = if POLICY.skip_spaces_forward {
        "beta"
    } else {
        " beta"
    };

    for text in ["can't beta", "32.3 beta"] {
        let mut field = TextInputField::new((), text.into(), false);
        field.input.set_caret(0, false);
        assert!(controller(ModifiersState::CONTROL).handle_keyboard_input(
            slice::from_mut(&mut field),
            &[],
            &key(Key::Named(NamedKey::Delete))
        ));
        assert_eq!(field.input.text(), remaining);
    }

    // A combining mark on the space after the word goes with that space,
    // never leaving the mark behind on its own.
    let mut field = TextInputField::new((), "a \u{301}b".into(), false);
    field.input.set_caret(0, false);
    assert!(controller(ModifiersState::CONTROL).handle_keyboard_input(
        slice::from_mut(&mut field),
        &[],
        &key(Key::Named(NamedKey::Delete))
    ));
    let remaining = if POLICY.skip_spaces_forward {
        "b"
    } else {
        " \u{301}b"
    };
    assert_eq!(field.input.text(), remaining);
}

#[test]
fn backspace_peels_marks_while_delete_removes_whole_characters() {
    // "e" + U+0301 is one user-perceived character of two code points.
    let decomposed = "xe\u{301}y";

    for (named, caret, remaining) in [
        (NamedKey::Backspace, 4, "xey"),
        (NamedKey::Delete, 1, "xy"),
        // Emoji sequences go whole in both directions.
        (NamedKey::Backspace, 12, "xy"),
    ] {
        let text = if caret == 12 {
            "x👩\u{200D}💻y"
        } else {
            decomposed
        };
        let mut field = TextInputField::new((), text.into(), false);
        field.input.set_caret(caret, false);
        assert!(controller(ModifiersState::empty()).handle_keyboard_input(
            slice::from_mut(&mut field),
            &[],
            &key(Key::Named(named))
        ));
        assert_eq!(field.input.text(), remaining, "{named:?} at {caret}");
        assert!(field.input.undo());
        assert_eq!(field.input.text(), text);
    }
}

#[test]
fn shift_delete_cuts_instead_of_deleting_forward() {
    // These controllers have no clipboard, so a cut must leave the text: the
    // shortcut never deletes what the clipboard did not take.
    for (anchor, caret) in [(0, 5), (3, 3)] {
        let mut field = TextInputField::new((), "alpha beta".into(), false);
        field.input.set_selection(anchor, caret);
        controller(ModifiersState::SHIFT).handle_keyboard_input(
            slice::from_mut(&mut field),
            &[],
            &key(Key::Named(NamedKey::Delete)),
        );
        assert_eq!(field.input.text(), "alpha beta");
        assert_eq!(field.input.selection_range(), anchor..caret);
    }
}

#[test]
fn ctrl_shift_backspace_follows_the_platform() {
    let mut field = TextInputField::new((), "alpha beta".into(), false);
    let layouts = [layout(&mut field.input)];
    field.input.set_caret(8, false);
    controller(ModifiersState::CONTROL | ModifiersState::SHIFT).handle_keyboard_input(
        slice::from_mut(&mut field),
        &layouts,
        &key(Key::Named(NamedKey::Backspace)),
    );

    // Linux deletes to the line's start; Windows has no such binding.
    let expected = if cfg!(target_os = "windows") {
        "alpha beta"
    } else {
        "ta"
    };
    assert_eq!(field.input.text(), expected);
}

#[test]
fn unbound_deletion_chords_do_nothing_even_with_event_text() {
    for modifiers in [
        ModifiersState::CONTROL | ModifiersState::ALT,
        ModifiersState::ALT_GRAPH,
    ] {
        for named in [NamedKey::Backspace, NamedKey::Delete] {
            let mut field = TextInputField::new((), "alpha beta".into(), false);
            field.input.set_selection(0, 5);
            let mut event = key(Key::Named(named));
            event.text = Some("x".into());
            assert!(!controller(modifiers).handle_keyboard_input(
                slice::from_mut(&mut field),
                &[],
                &event
            ));
            assert_eq!(field.input.text(), "alpha beta", "{modifiers:?} {named:?}");
            assert_eq!(field.input.selection_range(), 0..5);
        }
    }
}
