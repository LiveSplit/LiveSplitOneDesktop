//! Windowless contract tests call the provider through the SDK COM interfaces.
//! The real HWND/client regression exercises marshaling and notifications.
//! Build the same field publications and retained text identities as the runner.

use crate::{
    AccessibilityBuilder,
    accessibility::{Composition, rect_to_accesskit},
    graphics::{
        Rect,
        text::{Affinity, RectHeightStyle, RectWidthStyle},
    },
    platform::windowing::win32::accessibility::{context::Context, text, text_attributes},
    text::editor::{
        TextInput, TextInputLayout,
        accessibility::{EditableField, EditorDocument, FieldDocument},
        test_layout,
    },
};
use accesskit::{Node, NodeId, Role, TreeUpdate};
use std::{ffi::c_void, ptr, sync::Arc};
use windows::{
    Win32::{
        Foundation::{E_INVALIDARG, E_POINTER, HWND, S_OK},
        UI::Accessibility::*,
    },
    core::Interface,
};

#[track_caller]
pub(crate) fn publication(
    document: &EditorDocument,
    input: &TextInput,
    focus: bool,
) -> (TreeUpdate, Option<Composition>, NodeId) {
    let mut builder = AccessibilityBuilder::new("fixture", Rect::new_empty());
    let mut children = Vec::new();
    let mut field = Node::new(if input.is_secret_masked() {
        Role::PasswordInput
    } else {
        Role::TextInput
    });
    field.set_value(input.presentation_text(input.text()).as_ref());
    let id = builder.push_text_input(
        &mut vec![0],
        field,
        EditableField {
            input,
            document,
            layout: None,
            viewport: None,
        },
        None,
        &mut children,
    );
    if focus {
        builder.set_focus(id);
    }
    let (tree, paths, mark) = builder.finish(children).into_physical_parts(1.0);
    assert!(paths.contains_key(&id));
    assert!(
        tree.nodes
            .iter()
            .filter(|(_, node)| node.role() == Role::TextRun)
            .all(|(run, _)| !paths.contains_key(run))
    );
    (tree, mark.composition, id)
}

#[track_caller]
fn edit_pattern(ctx: &Arc<Context>) -> ITextEditProvider {
    let field = ctx.state.read().unwrap().tree.state().focus_id().unwrap();
    let element: IRawElementProviderSimple = ctx.element(field).into_interface();
    // SAFETY: The object owns its vtable and remains live through the call.
    unsafe { element.GetPatternProvider(UIA_TextEditPatternId) }
        .unwrap()
        .cast()
        .unwrap()
}

#[track_caller]
fn check_ranges(pattern: &ITextEditProvider, expected: Option<&str>) {
    let vtable = Interface::vtable(pattern);
    for get in [vtable.GetActiveComposition, vtable.GetConversionTarget] {
        let mut out = ptr::dangling_mut::<c_void>();
        // SAFETY: A null argument exercises the COM error contract. Otherwise
        // out is writable; its non-null sentinel must be overwritten on S_OK.
        unsafe {
            assert_eq!(get(pattern.as_raw(), ptr::null_mut()), E_POINTER);
            assert_eq!(get(pattern.as_raw(), &mut out), S_OK);
        }
        if let Some(text) = expected {
            assert!(!out.is_null() && out != ptr::dangling_mut());
            // SAFETY: Successful non-null out returns one owned range reference.
            let range = unsafe { ITextRangeProvider::from_raw(out) };
            // SAFETY: The returned provider and its owning range are live.
            assert_eq!(unsafe { range.GetText(-1) }.unwrap().to_string(), text);
        } else {
            assert!(out.is_null());
        }
    }
}

#[test]
fn retained_composition_queries_follow_reconversion_focus_and_cancellation() {
    let document = EditorDocument::default();
    let mut input = TextInput::new("🦀日本語!".into(), false);
    input.set_selection("🦀".len(), "🦀日本語".len());
    let (tree, _, _) = publication(&document, &input, true);
    let context = Context::new(HWND::default(), Arc::new(|_| {}), tree, true, false);
    let pattern = edit_pattern(&context);
    check_ranges(&pattern, None);
    input.set_preedit("にほんご".into(), None);
    let publish = |input: &TextInput, focus| {
        let (tree, mark, _) = publication(&document, input, focus);
        context.update(tree, mark, false);
    };
    publish(&input, true);
    check_ranges(&pattern, Some("にほんご"));
    publish(&input, false);
    check_ranges(&pattern, None);
    publish(&input, true);
    check_ranges(&pattern, Some("にほんご"));
    input.clear_preedit();
    publish(&input, true);
    check_ranges(&pattern, None);
}

#[test]
fn retained_ranges_cannot_query_a_newly_private_field_even_when_revealed() {
    for revealed in [false, true] {
        let document = EditorDocument::default();
        let mut input = TextInput::new("public".into(), false);
        input.set_preedit("before".into(), None);
        let (tree, mark, _) = publication(&document, &input, true);
        let context = Context::new(HWND::default(), Arc::new(|_| {}), tree.clone(), true, false);
        context.update(tree, mark, false);
        let pattern = edit_pattern(&context);
        check_ranges(&pattern, Some("before"));
        // SAFETY: The field publishes an accessible document at this point.
        let retained = unsafe { pattern.DocumentRange() }.unwrap();
        input.set_secret(true);
        input.set_secret_visible(revealed);
        input.set_preedit("sensitive".into(), None);
        let (tree, mark, _) = publication(&document, &input, true);
        context.update(tree, mark, false);
        if revealed {
            // The public and revealed roles are identical, so privacy must
            // also hold when the client's original COM identity is still live.
            check_ranges(&pattern, None);
        } else {
            // SAFETY: A masked control retired the previous TextInput identity.
            let error = unsafe { pattern.GetActiveComposition() }.unwrap_err();
            assert_eq!(error.code().0, UIA_E_ELEMENTNOTAVAILABLE as i32);
        }
        // SAFETY: Both references remain live after the document is withdrawn.
        unsafe {
            assert_eq!(
                pattern.DocumentRange().unwrap_err().code().0,
                UIA_E_ELEMENTNOTAVAILABLE as i32
            );
            assert_eq!(
                retained.GetText(-1).unwrap_err().code().0,
                UIA_E_ELEMENTNOTAVAILABLE as i32
            );
        }
        assert!(context.state.read().unwrap().composition.is_none());
        let focused = context
            .state
            .read()
            .unwrap()
            .tree
            .state()
            .focus_id()
            .unwrap();
        let element: IRawElementProviderSimple = context.element(focused).into_interface();
        // SAFETY: Each call borrows a live provider owned by this test.
        let text = unsafe { element.GetPatternProvider(UIA_TextPatternId) };
        if revealed {
            assert!(text.is_err());
        } else {
            // A new TextPattern can locate the caret using only the committed
            // circles. Neither the old public range nor the IME string survives.
            let text: ITextProvider = text.unwrap().cast().unwrap();
            // SAFETY: The new masked field publishes a valid document range.
            let masked = unsafe { text.DocumentRange() }.unwrap();
            // SAFETY: The range is live. It can only read the displayed mask.
            assert_eq!(unsafe { masked.GetText(-1) }.unwrap(), "●●●●●●");
            input.set_secret_visible(true);
            let (tree, mark, _) = publication(&document, &input, true);
            context.update(tree, mark, false);
            // SAFETY: The handle remains live after its source was withdrawn.
            assert_eq!(
                unsafe { masked.GetText(-1) }.unwrap_err().code().0,
                UIA_E_ELEMENTNOTAVAILABLE as i32
            );
        }
    }
}

#[test]
fn composition_can_start_inside_a_display_grapheme_and_span_multiple_text_runs() {
    let document = EditorDocument::default();
    let mut input = TextInput::new("a".repeat(300), false);
    input.set_preedit("\u{301}日\n本".into(), None);
    let (tree, mark, _) = publication(&document, &input, true);
    let context = Context::new(HWND::default(), Arc::new(|_| {}), tree.clone(), true, false);
    context.update(tree, mark, false);
    check_ranges(&edit_pattern(&context), Some("\u{301}日\n本"));
}

#[test]
fn removing_and_reusing_an_editor_path_invalidates_its_retained_ranges() {
    let document = EditorDocument::default();
    let input = TextInput::new("abc".into(), false);
    let (tree, _, _) = publication(&document, &input, true);
    let context = Context::new(HWND::default(), Arc::new(|_| {}), tree.clone(), true, false);
    let old = edit_pattern(&context);
    // SAFETY: This test controls the live provider and owns the returned range.
    let range = unsafe { old.DocumentRange() }.unwrap();
    let old_id = context
        .state
        .read()
        .unwrap()
        .tree
        .state()
        .focus_id()
        .unwrap();
    let empty = AccessibilityBuilder::new("fixture", Rect::new_empty())
        .finish(Vec::new())
        .into_parts()
        .0;
    context.update(empty, None, true);
    assert!(context.current_provider(old_id).is_none());
    context.update(tree, None, false);
    // SAFETY: COM references remain live although the backing field was removed.
    unsafe {
        assert_eq!(
            old.DocumentRange().unwrap_err().code().0,
            UIA_E_ELEMENTNOTAVAILABLE as i32
        );
        assert_eq!(
            range.GetText(-1).unwrap_err().code().0,
            UIA_E_ELEMENTNOTAVAILABLE as i32
        );
        assert_eq!(
            edit_pattern(&context)
                .DocumentRange()
                .unwrap()
                .GetText(-1)
                .unwrap()
                .to_string(),
            "abc"
        );
    }
}

/// Match the outer rectangle used by the windowless editor layout fixture.
pub(crate) fn painted_publication(
    input: &TextInput,
    document: &EditorDocument,
    layout: &TextInputLayout,
    viewport: Option<Rect>,
) -> (TreeUpdate, Option<Composition>, NodeId) {
    let bounds = Rect::from_wh(320.0, 80.0);
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut children = Vec::new();
    let mut node = Node::new(if input.is_secret_masked() {
        Role::PasswordInput
    } else if input.is_multiline() {
        Role::MultilineTextInput
    } else {
        Role::TextInput
    });
    node.set_bounds(rect_to_accesskit(bounds));
    let id = builder.push_text_input(
        &mut vec![0],
        node,
        EditableField {
            input,
            layout: Some(layout),
            document,
            viewport,
        },
        None,
        &mut children,
    );
    builder.set_focus(id);
    let (tree, _, mark) = builder.finish(children).into_physical_parts(1.0);
    (tree, mark.composition, id)
}

#[test]
fn empty_and_scrolled_masked_fields_report_the_painted_insertion_point() {
    for value in ["", "a🔒".repeat(40).as_str()] {
        for masked in [false, true] {
            let mut input = TextInput::new(value.into(), false);
            input.set_secret(masked);
            let layout = test_layout(&mut input);
            let area = layout.ime_cursor_area().unwrap();
            let mut document = EditorDocument::default();
            document.painted(&input.document_owner, input.revision());
            let (tree, _, id) = painted_publication(&input, &document, &layout, None);
            let tree = accesskit_consumer::Tree::new(tree, true);
            let field = tree.state().focus().unwrap();
            let range = field.text_selection().unwrap();
            assert!(range.is_degenerate());
            let rects = text::visible_rectangles(&range);
            assert_eq!(
                rects.len(),
                1,
                "masked {masked}, value length {}",
                value.len()
            );
            assert!(
                (rects[0].x0 - f64::from(area.position.x)).abs() <= 1.0,
                "{rects:?}, expected x {}",
                area.position.x
            );
            assert!(rects[0].height() > 0.0);
            if masked {
                let units = value.encode_utf16().count();
                assert_eq!(field.document_range().text(), "●".repeat(units));
                assert_eq!(range.start().to_global_utf16_index(), units);
                assert_eq!(
                    document.selection(&input, id, field.raw_text_selection().unwrap()),
                    Some((units, units))
                );
                assert!((rects[0].y0 - f64::from(area.position.y)).abs() <= 1.0);
            }
        }
    }
}

#[test]
fn masking_a_painted_field_withdraws_its_public_text_and_geometry_immediately() {
    let mut input = TextInput::new("x🔒 z".into(), false);
    let mut document = EditorDocument::default();
    let layout = test_layout(&mut input);
    document.painted(&input.document_owner, input.revision());
    let _ = painted_publication(&input, &document, &layout, None);
    input.set_secret(true);
    for composing in [false, true] {
        if composing {
            input.set_preedit("private".into(), None);
        }
        let (tree, mark, id) = painted_publication(&input, &document, &layout, None);
        assert!(mark.is_none());
        let tree = accesskit_consumer::Tree::new(tree, true);
        let field = tree.state().focus().unwrap();
        assert_eq!(field.document_range().text(), "●●●●●");
        assert!(text::visible_rectangles(&field.document_range()).is_empty());
        if composing {
            assert!(
                document
                    .selection(&input, id, field.raw_text_selection().unwrap())
                    .is_none()
            );
        }
    }
}

#[test]
fn masked_caret_uses_the_visible_side_of_a_viewport_edge() {
    let mut input = TextInput::new("abcdefgh".into(), false);
    input.set_secret(true);
    input.set_caret(3, false);
    input.set_caret_affinity(Affinity::Upstream);
    let layout = test_layout(&mut input);
    let mut doc = EditorDocument::default();
    doc.painted(&input.document_owner, input.revision());
    let boxes = |viewport| {
        let (tree, _, _) = painted_publication(&input, &doc, &layout, viewport);
        let tree = accesskit_consumer::Tree::new(tree, true);
        let field = tree.state().focus().unwrap();
        text::visible_rectangles(&field.text_selection().unwrap())
    };
    // Clip at the actual fourth glyph, before the consumer normalizes the
    // preceding circles to the first circle's advance. Skia can round those
    // advances differently by a small fraction of a logical pixel.
    let (paragraph, origin) = layout
        .document_paragraph(Rect::from_wh(320.0, 80.0))
        .unwrap();
    let x = origin.x
        + paragraph.get_rects_for_range(3..4, RectHeightStyle::Max, RectWidthStyle::Tight)[0]
            .rect
            .left;
    // At the exact boundary the preceding circle is fully clipped. Half a
    // pixel earlier its partial advance must not affect its full neighbors.
    for left in [x, x - 0.5] {
        let visible = boxes(Some(Rect::from_ltrb(left, 0.0, 320.0, 80.0)));
        assert_eq!(visible.len(), 1);
        assert!(
            (visible[0].x0 - f64::from(x)).abs() < 0.05,
            "{visible:?}, expected {x}"
        );
    }
}

#[test]
fn the_same_soft_wrap_offset_has_two_visual_caret_positions() {
    let mut input = TextInput::new("abcdef ".repeat(20), true);
    let mut document = EditorDocument::default();
    let layout = test_layout(&mut input);
    let (paragraph, _) = layout
        .document_paragraph(Rect::from_wh(320.0, 80.0))
        .unwrap();
    // ASCII makes the metrics' UTF-16 line offset also a model byte index.
    let at = paragraph.get_line_metrics()[1].start_index;
    input.set_caret(at, false);
    let mut lines = Vec::new();
    for affinity in [Affinity::Upstream, Affinity::Downstream] {
        input.set_caret_affinity(affinity);
        let layout = test_layout(&mut input);
        let area = layout.ime_cursor_area().unwrap();
        document.painted(&input.document_owner, input.revision());
        let (tree, _, _) = painted_publication(&input, &document, &layout, None);
        let tree = accesskit_consumer::Tree::new(tree, true);
        let field = tree.state().focus().unwrap();
        let selection = field.text_selection().unwrap();
        assert_eq!(selection.start().to_global_utf16_index(), at);
        let boxes = text::visible_rectangles(&selection);
        assert_eq!(boxes.len(), 1);
        assert!(
            (boxes[0].x0 - f64::from(area.position.x)).abs() <= 1.0,
            "{affinity:?}: {boxes:?} vs {}",
            area.position.x
        );
        lines.push(boxes[0].y0);
    }
    assert!(lines[0] < lines[1]);
}

#[test]
fn shaped_composition_has_visible_rectangles_on_each_line_and_rejects_stale_geometry() {
    let mut input = TextInput::new("🦀 ".into(), true);
    input.set_preedit("青א\nקור".into(), None);
    let layout = test_layout(&mut input);
    let mut document = EditorDocument::default();
    document.painted(&input.document_owner, input.revision());
    let boxes = |input: &TextInput, viewport| {
        let (tree, mark, _) = painted_publication(input, &document, &layout, viewport);
        let mark = mark.unwrap();
        let tree = accesskit_consumer::Tree::new(tree, true);
        let field = tree.state().focus().unwrap();
        let mut range = field
            .text_position_from_global_utf16_index(mark.range.start)
            .unwrap()
            .to_degenerate_range();
        range.set_end(
            field
                .text_position_from_global_utf16_index(mark.range.end)
                .unwrap(),
        );
        assert_eq!(range.text(), mark.text);
        range
            .bounding_boxes()
            .into_iter()
            .filter(|r| r.height() > 0.0 && r.width() > 0.0)
            .collect::<Vec<_>>()
    };
    let visible = boxes(&input, None);
    assert!(visible.len() >= 2, "{visible:?}");
    assert!(visible.first().unwrap().y1 <= visible.last().unwrap().y0);
    assert!(boxes(&input, Some(Rect::new_empty())).is_empty());
    input.set_preedit("다".into(), None);
    assert!(boxes(&input, None).is_empty());
}

#[test]
fn geometry_updates_keep_selections_but_a_new_model_cannot_reuse_text_or_paint() {
    let mut document = EditorDocument::default();
    let mut input = TextInput::new("one".into(), false);
    let layout = test_layout(&mut input);
    let revision = input.revision();
    document.painted(&input.document_owner, revision);
    let (first, _, id) = painted_publication(&input, &document, &layout, None);
    let field = &first.nodes.iter().find(|(node, _)| *node == id).unwrap().1;
    let selection = field.text_selection().unwrap();
    let (tree, _, _) =
        painted_publication(&input, &document, &layout, Some(Rect::from_wh(320.0, 80.0)));
    let field = &tree.nodes.iter().find(|(node, _)| *node == id).unwrap().1;
    assert_eq!(field.text_selection(), Some(selection));
    assert_eq!(document.selection(&input, id, selection), Some((3, 3)));

    // The public field handle permits replacing the whole TextInput. The new
    // instance can have the same revision and byte length as the previous one.
    input = TextInput::new("two".into(), false);
    assert_eq!(input.revision(), revision);
    assert!(document.selection(&input, id, selection).is_none());
    let (tree, _, _) = painted_publication(&input, &document, &layout, None);
    let tree = accesskit_consumer::Tree::new(tree, true);
    let field = tree.state().focus().unwrap();
    assert_eq!(field.document_range().text(), "two");
    assert!(
        field
            .document_range()
            .bounding_boxes()
            .iter()
            .all(|rect| rect.area() == 0.0)
    );
    assert!(document.selection(&input, id, selection).is_none());
}

#[test]
fn editor_selection_uses_utf8_bytes_and_search_uses_utf16_positions() {
    use crate::platform::accessibility::Request;
    use accesskit::{Action, ActionData};
    use std::sync::mpsc;
    use windows::core::BSTR;
    let mut input = TextInput::new("🦀 Äpfel ÄP".into(), false);
    let document = EditorDocument::default();
    let (tree, _, id) = publication(&document, &input, true);
    let (send, receive) = mpsc::channel();
    let context = Context::new(
        HWND::default(),
        Arc::new(move |r| send.send(r).unwrap()),
        tree,
        true,
        false,
    );
    let edit = edit_pattern(&context);
    // SAFETY: All input interfaces come from this live provider.
    unsafe {
        let doc = edit.DocumentRange().unwrap();
        let range = doc.FindText(&BSTR::from("äp"), true, true).unwrap();
        assert_eq!(range.GetText(-1).unwrap(), "ÄP");
        range.Select().unwrap();
    }
    let Request::Action(request) = receive.try_recv().unwrap() else {
        panic!("expected editor selection")
    };
    assert_eq!(request.action, Action::SetTextSelection);
    assert_eq!(request.target_node, id);
    let Some(ActionData::SetTextSelection(s)) = request.data else {
        panic!("missing range")
    };
    assert_eq!(
        document.selection(&input, id, &s),
        Some(("🦀 Äpfel ".len(), input.text().len()))
    );
    input.set_preedit("가".into(), None);
    let (tree, mark, _) = publication(&document, &input, true);
    context.update(tree, mark, true);
    // SAFETY: The provider is live. A TIP owns the marked selection.
    unsafe {
        assert_eq!(
            edit.DocumentRange().unwrap().Select().unwrap_err().code().0,
            UIA_E_INVALIDOPERATION as i32
        );
        let field = context
            .state
            .read()
            .unwrap()
            .tree
            .state()
            .focus_id()
            .unwrap();
        let element: IRawElementProviderSimple = context.element(field).into_interface();
        let child: ITextChildProvider = element
            .GetPatternProvider(UIA_TextChildPatternId)
            .unwrap()
            .cast()
            .unwrap();
        let embedded = child.TextRange().unwrap();
        assert_eq!(
            embedded.Select().unwrap_err().code().0,
            UIA_E_INVALIDOPERATION as i32
        );
        for align_top in [false, true] {
            embedded.ScrollIntoView(align_top).unwrap();
            let Request::Action(request) = receive.try_recv().unwrap() else {
                panic!("expected scroll to the embedded field")
            };
            assert_eq!(request.action, Action::ScrollIntoView);
            assert_eq!(request.target_node, id);
        }
    }
    input.set_preedit(String::new(), None);
    let (tree, mark, _) = publication(&document, &input, true);
    assert!(mark.is_none());
    context.update(tree, mark, true);
    assert!(document.selection(&input, id, &s).is_none());
    assert!(receive.try_recv().is_err());
}

#[test]
fn ordinary_labels_controls_and_actions_survive_native_provider_replacement() {
    use crate::platform::accessibility::Request;
    use accesskit::{Action, Toggled};
    use std::sync::mpsc;
    use windows::core::BSTR;
    let mut builder = AccessibilityBuilder::new("fixture", Rect::new_empty());
    let mut label = Node::new(Role::Label);
    label.set_value("日本語");
    let label = builder.push_node(&[0], label, Vec::new());
    let mut button = Node::new(Role::CheckBox);
    button.set_toggled(Toggled::False);
    button.add_action(Action::Click);
    button.push_labelled_by(label);
    let target = builder.push_node(&[1], button, Vec::new());
    builder.set_focus(target);
    let (send, receive) = mpsc::channel();
    let context = Context::new(
        HWND::default(),
        Arc::new(move |r| send.send(r).unwrap()),
        builder.finish(vec![label, target]).into_parts().0,
        true,
        false,
    );
    let field = context
        .state
        .read()
        .unwrap()
        .tree
        .state()
        .focus_id()
        .unwrap();
    let element: IRawElementProviderSimple = context.element(field).into_interface();
    // SAFETY: This test invokes the SDK interfaces on its own live checkbox.
    unsafe {
        let name = element.GetPropertyValue(UIA_NamePropertyId).unwrap();
        assert_eq!(BSTR::try_from(&name).unwrap(), "日本語");
        let toggle: IToggleProvider = element
            .GetPatternProvider(UIA_TogglePatternId)
            .unwrap()
            .cast()
            .unwrap();
        assert_eq!(toggle.ToggleState().unwrap(), ToggleState_Off);
        toggle.Toggle().unwrap();
        assert!(element.GetPatternProvider(UIA_TextEditPatternId).is_err());
    }
    let Request::Action(request) = receive.try_recv().unwrap() else {
        panic!("expected checkbox activation")
    };
    assert_eq!(
        (request.target_node, request.action),
        (target, Action::Click)
    );
}

#[test]
fn the_document_reports_the_editability_of_each_embedded_fields_text() {
    let document = EditorDocument::default();
    let input = TextInput::new("field".into(), false);
    let (mut tree, _, field) = publication(&document, &input, true);
    for disabled in [false, true] {
        if disabled {
            tree.nodes
                .iter_mut()
                .find(|(id, _)| *id == field)
                .unwrap()
                .1
                .set_disabled();
        }
        let ctx = Context::new(HWND::default(), Arc::new(|_| {}), tree.clone(), true, false);
        let state = ctx.state.read().unwrap();
        let owner = state.tree.state().root().children().next().unwrap();
        let range = owner.document_range();
        let attr = text_attributes::value(&range, UIA_IsReadOnlyAttributeId).unwrap();
        assert_eq!(bool::try_from(&attr).unwrap(), disabled);
    }
}

#[test]
fn character_and_word_moves_stop_on_the_last_nonempty_unit() {
    let input = TextInput::new("one e\u{301}".into(), false);
    let (tree, _, _) = publication(&EditorDocument::default(), &input, true);
    let ctx = Context::new(HWND::default(), Arc::new(|_| {}), tree, true, false);
    let edit = edit_pattern(&ctx);
    // SAFETY: Each range and the provider that created it remain live.
    unsafe {
        for (unit, count) in [(TextUnit_Character, 4), (TextUnit_Word, 1)] {
            let range = edit.DocumentRange().unwrap();
            range.ExpandToEnclosingUnit(unit).unwrap();
            assert_eq!(range.Move(unit, 100).unwrap(), count);
            assert_eq!(range.GetText(-1).unwrap(), "e\u{301}");
            assert_eq!(range.Move(unit, 1).unwrap(), 0);
            assert_eq!(range.GetText(-1).unwrap(), "e\u{301}");
            assert_eq!(range.Move(unit, -1).unwrap(), -1);
            let expected = if unit == TextUnit_Character {
                " "
            } else {
                "one "
            };
            assert_eq!(range.GetText(-1).unwrap(), expected);
        }

        let caret = edit.DocumentRange().unwrap();
        caret
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_Start,
                &caret,
                TextPatternRangeEndpoint_End,
            )
            .unwrap();
        assert_eq!(caret.Move(TextUnit_Character, 1).unwrap(), 0);
        assert!(caret.GetText(-1).unwrap().is_empty());
        caret.ExpandToEnclosingUnit(TextUnit_Character).unwrap();
        assert_eq!(caret.GetText(-1).unwrap(), "e\u{301}");
    }
}

#[test]
fn the_last_character_can_precede_empty_runs_in_the_window_document() {
    let mut builder = AccessibilityBuilder::new("fixture", Rect::new_empty());
    let mut runs = Vec::new();
    for (i, text) in ["e\u{301}", "", ""].into_iter().enumerate() {
        let mut run = Node::new(Role::TextRun);
        run.set_value(text);
        if !text.is_empty() {
            run.set_character_lengths([text.len() as u8]);
        }
        runs.push(builder.push_node(&[i], run, Vec::new()));
    }
    let tree = builder.finish(runs).into_physical_parts(1.0).0;
    let ctx = Context::new(HWND::default(), Arc::new(|_| {}), tree, true, false);
    let doc = ctx
        .state
        .read()
        .unwrap()
        .tree
        .state()
        .root()
        .children()
        .next()
        .unwrap()
        .id();
    let element: IRawElementProviderSimple = ctx.element(doc).into_interface();
    // SAFETY: The provider and range belong to the live fixture.
    unsafe {
        let text: ITextProvider = element
            .GetPatternProvider(UIA_TextPatternId)
            .unwrap()
            .cast()
            .unwrap();
        let caret = text.DocumentRange().unwrap();
        caret
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_Start,
                &caret,
                TextPatternRangeEndpoint_End,
            )
            .unwrap();
        caret.ExpandToEnclosingUnit(TextUnit_Character).unwrap();
        assert_eq!(caret.GetText(-1).unwrap(), "e\u{301}");
    }
}

#[test]
fn scan_text_reports_words_formatting_and_headings_in_both_directions() {
    use crate::{
        FontContext,
        appearance::theme::Appearance,
        graphics::{Color, text::FontMgr},
        widgets::{TextBlock, Widget},
    };
    use std::num::NonZeroUsize;
    use windows::{
        Win32::System::{Ole::SafeArrayDestroy, Variant::VARIANT},
        core::BSTR,
    };
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(240.0, 100.0);
    let mut style = Appearance::Dark.body_text_style();
    style.italic_hint = true;
    style.bold_hint = true;
    style.font_size = 24.0;
    style.color = Color::from_rgb(0x12, 0x34, 0x56);
    let mut builder = AccessibilityBuilder::new("fixture", bounds);
    let mut ids = Vec::new();
    builder.with_text_surface(Some(Color::from_rgb(1, 2, 3)), bounds, |b| {
        for (i, (text, heading)) in [
            ("First heading", true),
            ("first second", false),
            ("Last heading", true),
        ]
        .into_iter()
        .enumerate()
        {
            let mut block = TextBlock::new(text, style.clone());
            if heading {
                block = block.with_heading_level(NonZeroUsize::new(2).unwrap());
            }
            Widget::<()>::layout(
                &mut block,
                &fonts,
                Rect::from_xywh(0.0, i as f32 * 32.0, 240.0, 32.0),
            )
            .unwrap();
            Widget::<()>::append_accessibility(&block, b, &mut vec![i], &mut ids);
        }
    });
    let tree = builder.finish(ids).into_physical_parts(1.0).0;
    let ctx = Context::new(HWND::default(), Arc::new(|_| {}), tree, true, false);
    let (heading, label, doc) = {
        let state = ctx.state.read().unwrap();
        let doc = state.tree.state().root().children().next().unwrap();
        let mut children = doc.children().filter(|n| n.role() != Role::TextRun);
        let heading = children.next().unwrap();
        let label = children.next().unwrap();
        let start = label.document_start();
        let mut first = start.to_degenerate_range();
        first.set_end(start.forward_to_word_end());
        let visible = |r: accesskit_consumer::TextRange<'_>| {
            r.bounding_boxes()
                .into_iter()
                .filter(|b| b.area() > 0.0)
                .reduce(|a, b| a.union(b))
                .unwrap()
        };
        let first = visible(first);
        let all = visible(label.document_range());
        assert!(
            first.width() > 0.0 && first.width() < all.width(),
            "{first:?} of {all:?}"
        );
        assert_eq!(first.x0, all.x0);
        let caret = text::visible_rectangles(&doc.document_start().to_degenerate_range());
        assert_eq!(caret.len(), 1);
        assert!(caret[0].width() == 1.0 && caret[0].height() > 0.0);
        let start = doc
            .text_position_from_global_utf16_index("First heading".len())
            .unwrap();
        let mut newline = start.to_degenerate_range();
        newline.set_end(start.forward_to_character_end());
        assert_eq!(newline.text(), "\n");
        let edges = text::visible_rectangles(&newline);
        assert_eq!(edges.len(), 2);
        assert!(
            edges
                .iter()
                .all(|edge| edge.width() == 1.0 && edge.height() > 0.0)
        );
        assert!(edges[0].y0 < edges[1].y0);
        assert_eq!(edges[1].x0, first.x0);
        // Copying a heading's exclusive end into a caret leaves it upstream
        // of the newline. Expanding it must produce the same two rectangles.
        let upstream = start.biased_to_end();
        let mut copied = upstream.to_degenerate_range();
        copied.set_end(upstream.forward_to_character_end());
        assert_eq!(copied.text(), "\n");
        assert_eq!(text::visible_rectangles(&copied), edges);
        (heading.id(), label.id(), doc.id())
    };
    let heading: IRawElementProviderSimple = ctx.element(heading).into_interface();
    let label: IRawElementProviderSimple = ctx.element(label).into_interface();
    let doc: IRawElementProviderSimple = ctx.element(doc).into_interface();
    // SAFETY: Live, in-process SDK providers. Each successful array return
    // transfers one owned vector; release it after inspecting its length.
    unsafe {
        let level = heading
            .GetPropertyValue(UIA_HeadingLevelPropertyId)
            .unwrap();
        assert_eq!(i32::try_from(&level).unwrap(), HeadingLevel2.0);
        let dp: ITextProvider = doc
            .GetPatternProvider(UIA_TextPatternId)
            .unwrap()
            .cast()
            .unwrap();
        let lp: ITextProvider = label
            .GetPatternProvider(UIA_TextPatternId)
            .unwrap()
            .cast()
            .unwrap();
        let range = lp.DocumentRange().unwrap();
        range.ExpandToEnclosingUnit(TextUnit_Word).unwrap();
        assert_eq!(range.GetText(-1).unwrap().to_string().trim_end(), "first");
        assert_eq!(range.Move(TextUnit_Word, 1).unwrap(), 1);
        // Like the space after "first", the paragraph break before the next
        // word belongs to the preceding UIA word in the containing document.
        assert_eq!(range.GetText(-1).unwrap(), "second\n");
        let visible = lp.GetVisibleRanges().unwrap();
        assert_eq!((*visible).rgsabound[0].cElements, 1);
        SafeArrayDestroy(visible).unwrap();
        assert!(
            !BSTR::try_from(&range.GetAttributeValue(UIA_FontNameAttributeId).unwrap())
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            f64::try_from(&range.GetAttributeValue(UIA_FontSizeAttributeId).unwrap()).unwrap(),
            18.0
        );
        assert_eq!(
            i32::try_from(&range.GetAttributeValue(UIA_FontWeightAttributeId).unwrap()).unwrap(),
            700
        );
        assert!(
            bool::try_from(&range.GetAttributeValue(UIA_IsItalicAttributeId).unwrap()).unwrap()
        );
        assert_eq!(
            i32::try_from(
                &range
                    .GetAttributeValue(UIA_ForegroundColorAttributeId)
                    .unwrap()
            )
            .unwrap(),
            0x563412
        );
        assert_eq!(
            i32::try_from(
                &range
                    .GetAttributeValue(UIA_BackgroundColorAttributeId)
                    .unwrap()
            )
            .unwrap(),
            0x030201
        );
        let whole = dp.DocumentRange().unwrap();
        assert_eq!(
            whole.GetText(-1).unwrap(),
            "First heading\nfirst second\nLast heading"
        );
        let paragraph = whole.Clone().unwrap();
        paragraph.ExpandToEnclosingUnit(TextUnit_Paragraph).unwrap();
        assert_eq!(paragraph.GetText(-1).unwrap(), "First heading\n");
        assert_eq!(
            i32::try_from(&paragraph.GetAttributeValue(UIA_StyleIdAttributeId).unwrap()).unwrap(),
            StyleId_Heading2.0
        );
        assert_eq!(
            f64::try_from(
                &paragraph
                    .GetAttributeValue(UIA_FontSizeAttributeId)
                    .unwrap()
            )
            .unwrap(),
            18.0
        );
        for backward in [false, true] {
            let body = whole
                .FindAttribute(
                    UIA_StyleIdAttributeId,
                    &VARIANT::from(StyleId_Normal.0),
                    backward,
                )
                .unwrap();
            assert_eq!(body.GetText(-1).unwrap(), "first second");
        }
        let all_bold = whole
            .FindAttribute(UIA_FontWeightAttributeId, &VARIANT::from(700), false)
            .unwrap();
        assert_eq!(all_bold.GetText(-1).unwrap(), whole.GetText(-1).unwrap());
        for (backwards, expected) in [(false, "First heading"), (true, "Last heading")] {
            let found = whole
                .FindAttribute(
                    UIA_StyleIdAttributeId,
                    &VARIANT::from(StyleId_Heading2.0),
                    backwards,
                )
                .unwrap();
            assert_eq!(found.GetText(-1).unwrap(), expected);
            let owner = found.GetEnclosingElement().unwrap();
            assert_eq!(
                i32::try_from(&owner.GetPropertyValue(UIA_HeadingLevelPropertyId).unwrap())
                    .unwrap(),
                HeadingLevel2.0
            );
        }
    }
}

#[track_caller]
fn inline_paragraph() -> TreeUpdate {
    use crate::accessibility::RunLine;
    use accesskit::{TextPosition, TextSelection};
    let mut builder = AccessibilityBuilder::new("fixture", Rect::from_wh(240.0, 100.0));
    let mut line = RunLine::default();
    let mut children = Vec::new();
    let mut first_run = None;
    for (index, (role, text)) in [
        (Role::Label, "Read "),
        (Role::Link, "sample link"),
        (Role::Label, "."),
    ]
    .into_iter()
    .enumerate()
    {
        let mut run = Node::new(Role::TextRun);
        run.set_value(text);
        run.set_character_lengths(vec![1; text.len()]);
        run.set_word_starts([0]);
        let id = builder.push_inline_run(&[0, index, 0], run, 0, &mut line);
        first_run.get_or_insert(id);
        children.push(builder.push_node(&[0, index], Node::new(role), vec![id]));
    }
    let mut icon = Node::new(Role::Button);
    icon.set_bounds(accesskit::Rect::new(0.0, 0.0, 12.0, 12.0));
    let icon = builder.push_atomic_control(&[0, 3], icon);
    children.insert(1, icon);
    let paragraph = builder.push_node(&[0], Node::new(Role::Paragraph), children);
    let anchor = TextPosition {
        node: first_run.unwrap(),
        character_index: 0,
    };
    let mut document = Node::new(Role::Document);
    document.add_action(accesskit::Action::SetTextSelection);
    document.set_text_selection(TextSelection {
        anchor,
        focus: anchor,
    });
    let document = builder.push_node(&[1], document, vec![paragraph]);
    builder.set_focus(document);
    let mut title_run = Node::new(Role::TextRun);
    title_run.set_value("Title");
    title_run.set_character_lengths([1; 5]);
    title_run.set_word_starts([0]);
    let run = builder.push_node(&[2, 0], title_run, Vec::new());
    let title = builder.push_node(&[2], Node::new(Role::Heading), vec![run]);
    let mut footer_run = Node::new(Role::TextRun);
    footer_run.set_value("End");
    footer_run.set_character_lengths([1; 3]);
    footer_run.set_word_starts([0]);
    let run = builder.push_node(&[3, 0], footer_run, Vec::new());
    let footer = builder.push_node(&[3], Node::new(Role::Label), vec![run]);
    builder
        .finish(vec![title, document, footer])
        .into_physical_parts(1.0)
        .0
}

#[test]
fn narrator_can_compare_and_copy_endpoints_between_the_window_and_markdown() {
    use crate::platform::accessibility::Request;
    use windows::core::BSTR;
    let (send, receive) = std::sync::mpsc::channel();
    let ctx = Context::new(
        HWND::default(),
        Arc::new(move |r| send.send(r).unwrap()),
        inline_paragraph(),
        true,
        false,
    );
    let (outer, inner, target, link_run) = {
        let state = ctx.state.read().unwrap();
        let tree = state.tree.state();
        let outer = tree.root().children().next().unwrap();
        let inner = tree.focus().unwrap();
        let link = inner
            .children()
            .next()
            .unwrap()
            .children()
            .find(|n| n.role() == Role::Link)
            .unwrap();
        (
            outer.id(),
            inner.id(),
            inner.locate().0,
            link.children().next().unwrap().locate().0,
        )
    };
    let text = |id| {
        let element: IRawElementProviderSimple = ctx.element(id).into_interface();
        // SAFETY: Both document providers belong to this live fixture.
        unsafe { element.GetPatternProvider(UIA_TextPatternId) }
            .unwrap()
            .cast::<ITextProvider>()
            .unwrap()
    };
    let inner_id = inner;
    let (outer, inner) = (text(outer), text(inner));

    // SAFETY: All ranges and providers belong to the live fixture.
    unsafe {
        let window = outer.DocumentRange().unwrap();
        let body = inner.DocumentRange().unwrap();
        let title = window.FindText(&BSTR::from("Title"), false, false).unwrap();
        let word = body.FindText(&BSTR::from("sample"), false, false).unwrap();
        let same = window
            .FindText(&BSTR::from("sample"), false, false)
            .unwrap();
        assert!(word.Compare(&same).unwrap().as_bool());
        assert_eq!(
            title
                .CompareEndpoints(
                    TextPatternRangeEndpoint_End,
                    &word,
                    TextPatternRangeEndpoint_Start
                )
                .unwrap(),
            -1
        );
        let cursor = word.Clone().unwrap();
        cursor
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_Start,
                &title,
                TextPatternRangeEndpoint_Start,
            )
            .unwrap();
        assert!(cursor.GetText(-1).unwrap().to_string().starts_with("Title"));
        assert_eq!(
            cursor.Select().unwrap_err().code().0,
            UIA_E_INVALIDOPERATION as i32
        );
        cursor
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_Start,
                &same,
                TextPatternRangeEndpoint_Start,
            )
            .unwrap();
        assert!(cursor.Clone().unwrap().Compare(&word).unwrap().as_bool());
        cursor.Select().unwrap();
        let Request::Action(request) = receive.try_recv().unwrap() else {
            panic!("expected selection action")
        };
        assert_eq!(
            (request.target_node, request.action),
            (target, accesskit::Action::SetTextSelection)
        );
        let Some(accesskit::ActionData::SetTextSelection(selected)) = request.data else {
            panic!("expected both Markdown endpoints")
        };
        assert_eq!(
            (selected.anchor.node, selected.anchor.character_index),
            (link_run, 0)
        );
        assert_eq!(
            (selected.focus.node, selected.focus.character_index),
            (link_run, 6)
        );

        // A collapsed range copied to the end of Markdown can be represented
        // on the following window separator. The widget can select its own
        // last insertion point, but knows nothing about that separator's ID.
        for endpoint in [TextPatternRangeEndpoint_Start, TextPatternRangeEndpoint_End] {
            cursor
                .MoveEndpointByRange(endpoint, &body, TextPatternRangeEndpoint_End)
                .unwrap();
        }
        cursor.Select().unwrap();
        let Request::Action(request) = receive.try_recv().unwrap() else {
            panic!("expected caret action")
        };
        let Some(accesskit::ActionData::SetTextSelection(caret)) = request.data else {
            panic!("expected Markdown caret")
        };
        let state = ctx.state.read().unwrap();
        let expected = state.tree.state().focus().unwrap().document_end().to_raw();
        assert_eq!((caret.anchor, caret.focus), (expected, expected));
        drop(state);

        // A range promoted to window coordinates must still retire with its
        // original provider, even if a clone is the handle the reader kept.
        let clone = cursor.Clone().unwrap();
        ctx.remove(inner_id);
        assert_eq!(
            clone.GetText(-1).unwrap_err().code().0,
            UIA_E_ELEMENTNOTAVAILABLE as i32
        );
    }
}

#[test]
fn narrator_can_expand_an_inline_label_to_a_paragraph_across_a_link() {
    use windows::{
        Win32::System::Ole::{SafeArrayDestroy, SafeArrayGetElement},
        core::{BSTR, IUnknown},
    };
    let ctx = Context::new(
        HWND::default(),
        Arc::new(|_| {}),
        inline_paragraph(),
        true,
        false,
    );
    let (doc, label, link) = {
        let state = ctx.state.read().unwrap();
        let doc = state.tree.state().focus().unwrap();
        let para = doc.children().next().unwrap();
        let mut children = para.children().filter(|n| n.role() != Role::Button);
        (
            doc.id(),
            children.next().unwrap().id(),
            children.next().unwrap().id(),
        )
    };
    let doc: IRawElementProviderSimple = ctx.element(doc).into_interface();
    let label: IRawElementProviderSimple = ctx.element(label).into_interface();
    let link: IRawElementProviderSimple = ctx.element(link).into_interface();
    // SAFETY: All providers belong to the same live in-process tree and every
    // SDK interface remains owned until its final use.
    unsafe {
        let parent: ITextProvider = doc
            .GetPatternProvider(UIA_TextPatternId)
            .unwrap()
            .cast()
            .unwrap();
        let label_text: ITextProvider = label
            .GetPatternProvider(UIA_TextPatternId)
            .unwrap()
            .cast()
            .unwrap();
        let embedded: ITextChildProvider = link
            .GetPatternProvider(UIA_TextChildPatternId)
            .unwrap()
            .cast()
            .unwrap();
        assert_eq!(embedded.TextContainer().unwrap(), doc);
        let link_text = embedded.TextRange().unwrap();
        assert_eq!(link_text.GetText(-1).unwrap(), "sample link");
        assert_eq!(
            label_text.RangeFromChild(&link).unwrap_err().code(),
            E_INVALIDARG
        );
        assert!(
            link_text
                .Compare(&parent.RangeFromChild(&link).unwrap())
                .unwrap()
                .as_bool()
        );
        assert_eq!(
            label_text.SupportedTextSelection().unwrap(),
            SupportedTextSelection_Single
        );
        let selections = label_text.GetSelection().unwrap();
        assert_eq!((*selections).rgsabound[0].cElements, 1);
        let mut selected: Option<IUnknown> = None;
        SafeArrayGetElement(selections, &0, ptr::from_mut(&mut selected).cast()).unwrap();
        SafeArrayDestroy(selections).unwrap();
        let selection: ITextRangeProvider = selected.unwrap().cast().unwrap();
        selection.ExpandToEnclosingUnit(TextUnit_Line).unwrap();
        assert_eq!(selection.GetText(-1).unwrap(), "Read sample link.");
        let range = label_text.DocumentRange().unwrap();
        let found = parent
            .DocumentRange()
            .unwrap()
            .FindText(&BSTR::from("Read "), false, false)
            .unwrap();
        assert!(range.Compare(&found).unwrap().as_bool());
        assert_eq!(range.GetText(-1).unwrap(), "Read ");
        assert_eq!(
            range
                .CompareEndpoints(
                    TextPatternRangeEndpoint_End,
                    &link_text,
                    TextPatternRangeEndpoint_Start
                )
                .unwrap(),
            0
        );
        // Narrator reads a paragraph starting from the label immediately before
        // a hyperlink. Its visual line spans three separate semantic elements.
        range.ExpandToEnclosingUnit(TextUnit_Paragraph).unwrap();
        assert_eq!(range.GetText(-1).unwrap(), "Read sample link.");
        let embedded_children = range.GetChildren().unwrap();
        assert_eq!((*embedded_children).rgsabound[0].cElements, 3);
        SafeArrayDestroy(embedded_children).unwrap();
        assert!(
            range
                .Compare(&parent.DocumentRange().unwrap())
                .unwrap()
                .as_bool()
        );
    }
}

#[test]
fn settings_rows_expose_separate_labels_and_clipped_embedded_control_ranges() {
    use crate::platform::accessibility::Request;
    use std::sync::mpsc;
    use windows::core::BSTR;

    // Match Settings' main landmark, table, row and cell nesting. The viewport
    // clips the second control vertically while the control remains navigable.
    let mut builder = AccessibilityBuilder::new("fixture", Rect::from_wh(260.0, 100.0));
    let mut rows = Vec::new();
    builder.with_text_surface(None, Rect::from_wh(240.0, 45.0), |b| {
        for (row, label) in ["Language", "Theme"].into_iter().enumerate() {
            let y = row as f64 * 32.0;
            let mut run = Node::new(Role::TextRun);
            run.set_value(label);
            run.set_character_lengths(vec![1; label.len()]);
            run.set_word_starts([0]);
            let run = b.push_node(&[0, row, 0, 0, 0], run, Vec::new());
            let text = b.push_node(&[0, row, 0, 0], Node::new(Role::Label), vec![run]);
            let left = b.push_node(&[0, row, 0], Node::new(Role::Cell), vec![text]);
            let mut combo = Node::new(Role::ComboBox);
            combo.set_bounds(accesskit::Rect::new(130.0, y, 250.0, y + 28.0));
            let combo = b.push_atomic_control(&[0, row, 1, 0], combo);
            let right = b.push_node(&[0, row, 1], Node::new(Role::Cell), vec![combo]);
            rows.push(b.push_node(&[0, row], Node::new(Role::Row), vec![left, right]));
        }
    });
    let table = builder.push_node(&[0], Node::new(Role::Table), rows);
    let main = builder.push_node(&[], Node::new(Role::Main), vec![table]);
    let (tree, paths, _) = builder.finish(vec![main]).into_physical_parts(1.0);
    let (send, receive) = mpsc::channel();
    let ctx = Context::new(
        HWND::default(),
        Arc::new(move |r| send.send(r).unwrap()),
        tree,
        true,
        false,
    );
    let (doc, combo, theme) = {
        let state = ctx.state.read().unwrap();
        let doc = state.tree.state().focus().unwrap();
        assert_eq!(doc.role(), Role::Document);
        assert_eq!(
            doc.document_range().text(),
            "Language\n\u{fffc}\nTheme\n\u{fffc}"
        );
        let mut objects = doc.filtered_children(|n| {
            if n.role() == Role::ComboBox {
                accesskit_consumer::FilterResult::Include
            } else {
                accesskit_consumer::FilterResult::ExcludeNode
            }
        });
        let combo = objects.nth(1).unwrap();
        let item = combo.children().next().unwrap();
        assert_eq!(
            item.bounding_box().unwrap(),
            accesskit::Rect::new(130.0, 32.0, 240.0, 45.0)
        );
        assert!(!paths.contains_key(&item.locate().0));
        assert!(paths.contains_key(&combo.locate().0));
        let theme = paths
            .iter()
            .find(|(_, path)| path.as_slice() == [0, 1, 0, 0, 0])
            .unwrap()
            .0;
        (doc.id(), combo.id(), *theme)
    };
    let doc: IRawElementProviderSimple = ctx.element(doc).into_interface();
    let target = combo;
    let combo: IRawElementProviderSimple = ctx.element(combo).into_interface();
    // SAFETY: All three SDK interfaces borrow the same in-process publication.
    unsafe {
        let text: ITextProvider = doc
            .GetPatternProvider(UIA_TextPatternId)
            .unwrap()
            .cast()
            .unwrap();
        let range = text.RangeFromChild(&combo).unwrap();
        assert_eq!(range.GetText(-1).unwrap(), "\u{fffc}");
        assert_eq!(range.GetEnclosingElement().unwrap(), combo);
        range.ScrollIntoView(true).unwrap();
        let label = text
            .DocumentRange()
            .unwrap()
            .FindText(&BSTR::from("Theme\n"), false, false)
            .unwrap();
        label.ScrollIntoView(false).unwrap();
        let child: ITextChildProvider = combo
            .GetPatternProvider(UIA_TextChildPatternId)
            .unwrap()
            .cast()
            .unwrap();
        assert!(
            range
                .Compare(&child.TextRange().unwrap())
                .unwrap()
                .as_bool()
        );
    }
    let Request::Action(request) = receive.try_recv().unwrap() else {
        panic!("expected scroll request")
    };
    assert_eq!(request.action, accesskit::Action::ScrollIntoView);
    assert_eq!(
        ctx.state
            .read()
            .unwrap()
            .tree
            .state()
            .node_by_id(target)
            .unwrap()
            .locate()
            .0,
        request.target_node
    );
    let Request::Action(request) = receive.try_recv().unwrap() else {
        panic!("expected scroll to row label")
    };
    assert_eq!(request.target_node, theme);
}
