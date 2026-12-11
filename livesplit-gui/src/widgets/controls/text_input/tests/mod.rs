//! Existing secret-input editing, focus, accessibility and pointer regressions.
//!
//! Owns raster fixtures and widget-level assertions; production behavior belongs
//! to the parent and its private impl modules. Hermetic tests use raster surfaces;
//! the Windows pointer harness retains its separate-process desktop requirement
//! and ignore/cfg attributes. Appearance fixtures use explicit readers and keep
//! callback counts and input/controller lifetimes observable without global state.

mod focus;
// Caret paging belongs to the portable editing engine.
#[cfg(not(native_text))]
mod page;
mod status;

use crate::{
    AccessibilityBuilder, FontContext, PopupCommandQueue, PopupResult, PopupValue,
    appearance::theme::{self, FONT_SIZE_CONTROL, FONT_SIZE_TEXT_BOX},
    graphics::{surfaces, text::FontMgr},
    interaction::events::{CursorIcon, NamedKey},
    text::editor::{
        EditCommand, ScrollTarget, TextInput as TextInputModel, TextInputCaption, TextInputStyle,
        TextInputSuggestion, controller_without_clipboard, native,
    },
    widgets::{Event, RenderState, controls::text_input::*},
};
// The kill buffer holds text only for the portable engine's kills.
#[cfg(not(native_text))]
use crate::text::editor::KillBuffer;
use accesskit::{Action, ActionData, ActionRequest, NodeId, Role, TreeId};
use std::ptr;

struct Chrome;

struct SuggestionChrome;

#[test]
fn native_edits_project_committed_unicode_without_replaying_expired_focus() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "before".into(), false);
    let mut widget = TextInput::with_controller(
        model.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    assert!(Widget::<()>::focus_first(&mut widget));
    let target = Widget::<()>::editing(&widget).unwrap().target;
    let mut edit = native::Edit {
        target: native::EditTarget::Focus(target),
        value: Some(native::Value {
            text: "é🔒한".into(),
            selection: 1..3,
            additional: Vec::new(),
        }),
        command: None,
        composing: false,
        composition_changed: false,
    };
    assert!(Widget::<()>::handle_event(&mut widget, Event::NativeText(&edit)).needs_redraw);
    model.with_field_mut(|field| {
        assert_eq!(field.input.text(), "é🔒한");
        assert_eq!(field.input.selected_text().as_deref(), Some("🔒"));
        // The projected value enters no undo history of the model's own.
        #[cfg(not(native_text))]
        assert!(!field.input.can_undo());
    });

    assert!(Widget::<()>::clear_focus(&mut widget));
    assert!(Widget::<()>::focus_first(&mut widget));
    edit.value = Some(native::Value {
        text: "stale".into(),
        selection: 0..0,
        additional: Vec::new(),
    });
    assert!(!Widget::<()>::handle_event(&mut widget, Event::NativeText(&edit)).needs_redraw);
    assert_eq!(model.text(), "é🔒한");
}

#[test]
fn a_native_move_only_updates_the_original_blurred_field_and_value() {
    use crate::text::editor::body::NativeBody;
    use std::rc::Rc;

    let queue = PopupCommandQueue::new();
    let make_field = || {
        let model = TextInputHandle::new(Chrome, "a🎨b".into(), false);
        let mut widget = TextInput::with_controller(
            model.clone(),
            &queue.producer(),
            controller_without_clipboard(),
        );
        widget.native = NativeBody::bind(true);
        render(&mut widget);
        (widget, model)
    };
    let (mut source, model) = make_field();
    let (mut other, _) = make_field();
    let mount = model
        .with_field_mut(|field| source.native.candidate(&field.input, false))
        .unwrap()
        .activity;
    let edit = native::Edit {
        target: native::EditTarget::DragSource {
            body: Rc::downgrade(&mount),
            before: "a🎨b".into(),
        },
        value: Some(native::Value {
            text: "ab".into(),
            selection: 1..1,
            additional: Vec::new(),
        }),
        command: None,
        composing: false,
        composition_changed: false,
    };
    assert!(!Widget::<()>::handle_event(&mut other, Event::NativeText(&edit)).needs_redraw);
    assert!(Widget::<()>::handle_event(&mut source, Event::NativeText(&edit)).needs_redraw);
    assert_eq!(model.text(), "ab");
    model.with_field_mut(|field| field.input.set_text_and_reset_history("changed".into()));
    assert!(!Widget::<()>::handle_event(&mut source, Event::NativeText(&edit)).needs_redraw);
    assert_eq!(model.text(), "changed");
}

// Compositions and undo history belong to the portable engine's model.
#[cfg(not(native_text))]
#[test]
fn scroll_intentions_preserve_selection_and_history_and_respect_composition() {
    use crate::widgets::ScrollRequest;

    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "original".into(), false);

    let mut input = TextInput::with_controller(
        model.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    let kill_buffer = KillBuffer::default();
    let targets = [
        ScrollTarget::DocumentStart,
        ScrollTarget::DocumentEnd,
        ScrollTarget::PageUp,
        ScrollTarget::PageDown,
    ];

    for focused in [false, true] {
        if focused {
            assert!(Widget::<()>::focus_first(&mut input));
        }

        model.with_field_mut(|field| {
            field.input.set_selection(0, "original".len());
            field.input.replace_selection("é中 changed");
            field.input.set_selection("é".len(), "é中".len());
        });

        for composing in [false, true] {
            model.with_field_mut(|field| {
                if composing {
                    field.input.set_preedit("한".into(), Some((0, 3)));
                }
            });
            let caret = model.with_field_mut(|field| field.input.display_caret());

            for target in targets {
                let update = Widget::<()>::handle_event(
                    &mut input,
                    Event::Edit {
                        command: EditCommand::Scroll(target),
                        repeat: false,
                        kill_buffer: &kill_buffer,
                        viewport: None,
                    },
                );

                assert_eq!(
                    update.scroll_request,
                    (focused && !composing).then_some(ScrollRequest::To(target))
                );

                assert!(!update.needs_redraw);
                assert!(update.message.is_none());
                model.with_field_mut(|field| {
                    assert_eq!(field.input.text(), "é中 changed");
                    assert_eq!(field.input.selection_range(), "é".len().."é中".len());
                    assert_eq!(field.input.display_caret(), caret);
                    assert_eq!(field.input.has_active_preedit(), composing);
                });
            }

            model.with_field_mut(|field| field.input.clear_preedit());
        }

        model.with_field_mut(|field| {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "original");
        });
    }
}

// Interpreted edits apply through the portable engine.
#[cfg(not(native_text))]
#[test]
fn interpreted_kill_and_yank_share_the_session_without_exporting_secret_text() {
    use crate::text::editor::Boundary;

    let queue = PopupCommandQueue::new();
    let kill_buffer = KillBuffer::default();

    let edit = |command| Event::Edit {
        command,
        repeat: false,
        kill_buffer: &kill_buffer,
        viewport: None,
    };

    let source = TextInputHandle::new(Chrome, "é中 shared".into(), false);

    let mut input = TextInput::with_controller(
        source.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    assert!(Widget::<()>::focus_first(&mut input));
    Widget::<()>::handle_event(&mut input, edit(EditCommand::SelectAll));

    assert!(
        Widget::<()>::handle_event(&mut input, edit(EditCommand::Kill(Boundary::ParagraphEnd)))
            .needs_redraw
    );

    assert_eq!(source.text(), "");
    Widget::<()>::handle_event(&mut input, edit(EditCommand::Undo));
    assert_eq!(source.text(), "é中 shared");
    drop(input);
    drop(source);

    // Destroying the source, and killing in a revealed password field, must
    // neither clear the session nor retain/export the password's contents.
    let secret = TextInputHandle::new(Chrome, "private".into(), false);
    secret.with_field_mut(|field| {
        field.input.set_secret(true);
        field.input.set_secret_visible(true);
    });

    let mut password = TextInput::with_controller(
        secret.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    assert!(Widget::<()>::focus_first(&mut password));
    Widget::<()>::handle_event(&mut password, edit(EditCommand::SelectAll));

    Widget::<()>::handle_event(
        &mut password,
        edit(EditCommand::Kill(Boundary::ParagraphEnd)),
    );

    assert_eq!(secret.text(), "");
    drop(password);

    let destination = TextInputHandle::new(Chrome, String::new(), false);

    let mut input = TextInput::with_controller(
        destination.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    assert!(Widget::<()>::focus_first(&mut input));
    assert!(Widget::<()>::handle_event(&mut input, edit(EditCommand::Yank)).needs_redraw);
    assert_eq!(destination.text(), "é中 shared");
    Widget::<()>::handle_event(&mut input, edit(EditCommand::Undo));
    assert_eq!(destination.text(), "");
}

#[test]
fn edit_context_expires_on_eye_button_focus_and_does_not_retain_a_dropped_view() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "credential".into(), false);
    model.with_field_mut(|field| field.input.set_secret(true));
    let mut input =
        TextInput::with_controller(model, &queue.producer(), controller_without_clipboard());
    Widget::<()>::layout(
        &mut input,
        &FontContext::new(FontMgr::new()),
        Rect::from_xywh(0.0, 0.0, 320.0, 40.0),
    )
    .unwrap();
    assert!(Widget::<()>::focus_first(&mut input));
    let field = Widget::<()>::editing(&input).unwrap();
    assert!(Widget::<()>::advance_focus_within(&mut input, false));
    assert!(Widget::<()>::editing(&input).is_none());

    let update = Widget::<()>::handle_event(
        &mut input,
        Event::Edit {
            command: EditCommand::Scroll(ScrollTarget::DocumentEnd),
            repeat: false,
            kill_buffer: &Default::default(),
            viewport: None,
        },
    );

    assert!(update.scroll_request.is_none());
    assert!(!field.target.is_live());
    assert!(Widget::<()>::advance_focus_within(&mut input, true));
    let refocused = Widget::<()>::editing(&input).unwrap();
    assert!(!refocused.target.matches(&field.target));
    drop(input);
    assert!(!refocused.target.is_live());
}

// Interpreted edits apply through the portable engine.
#[cfg(not(native_text))]
#[test]
fn interpreted_edits_keep_undo_preedit_and_unfocused_fields_local() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "original".into(), false);

    let mut input = TextInput::with_controller(
        model.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    let kill_buffer = KillBuffer::default();

    let edit = |command| Event::Edit {
        command,
        repeat: false,
        kill_buffer: &kill_buffer,
        viewport: None,
    };

    // A broadcast or stale root event must not mutate an unfocused field.
    Widget::<()>::handle_event(&mut input, edit(EditCommand::SelectAll));
    Widget::<()>::handle_event(&mut input, edit(EditCommand::DeleteSelection));
    assert_eq!(model.text(), "original");

    assert!(Widget::<()>::focus_first(&mut input));
    Widget::<()>::handle_event(&mut input, edit(EditCommand::SelectAll));
    Widget::<()>::handle_event(&mut input, edit(EditCommand::DeleteSelection));
    assert_eq!(model.text(), "");
    Widget::<()>::handle_event(&mut input, edit(EditCommand::Undo));
    assert_eq!(model.text(), "original");
    Widget::<()>::handle_event(&mut input, edit(EditCommand::Redo));
    assert_eq!(model.text(), "");

    model.with_field_mut(|field| field.input.set_preedit("한".into(), Some((0, 3))));
    Widget::<()>::handle_event(&mut input, edit(EditCommand::Cancel));
    model.with_field_mut(|field| assert!(!field.input.has_active_preedit()));
    assert!(Widget::<()>::has_focus(&input));
    Widget::<()>::handle_event(&mut input, edit(EditCommand::Cancel));
    assert!(!Widget::<()>::has_focus(&input));
}

#[test]
fn retained_mount_reuses_editing_state_without_keeping_the_view_alive() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "original".into(), false);
    let mut first = TextInput::retained_with_overlays(model.clone(), &queue.producer());
    assert!(Widget::<()>::focus_first(&mut first));
    model.with_field_mut(|field| {
        field.input.select_all();
        field.input.insert_text("é中 retained");
        field.input.set_selection(0, "é中".len());
        // Compositions reach the model only with the portable engine.
        #[cfg(not(native_text))]
        field.input.set_preedit("한".into(), Some((0, 0)));
    });
    let weak = Rc::downgrade(&first.view);
    let replacement = TextInput::retained_with_overlays(model.clone(), &queue.producer());
    assert!(Rc::ptr_eq(&first.view, &replacement.view));
    let source = first.view.borrow().suggestion_popup.source.clone();

    assert!(
        replacement
            .view
            .borrow()
            .suggestion_popup
            .source
            .matches(&source)
    );

    drop(first);
    assert!(Widget::<()>::has_focus(&replacement));
    assert!(Widget::<()>::ime_allowed(&replacement));
    model.with_field_mut(|field| {
        assert_eq!(field.input.selected_text().as_deref(), Some("é中"));
        // The composition and the undo history survive with the mount.
        #[cfg(not(native_text))]
        {
            assert!(field.input.has_active_preedit());
            field.input.clear_preedit();
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "original");
        }
    });
    drop(replacement);

    assert!(
        weak.upgrade().is_none(),
        "the model owns no strong view reference"
    );

    let next = TextInput::retained_with_overlays(model.clone(), &queue.producer());

    assert!(
        !Widget::<()>::has_focus(&next),
        "an unmounted input initializes normally"
    );
}

#[test]
fn refreshing_a_retained_value_preserves_only_the_focused_selection() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "abcd".into(), false);
    let mut view = TextInput::retained_with_overlays(model.clone(), &queue.producer());
    assert!(Widget::<()>::focus_first(&mut view));

    // Keep the direction of a selection made from the end. Partial ranges
    // and insertion points remain valid when the new text uses more bytes.
    model.with_field_mut(|field| field.input.set_selection(4, 0));
    model.refresh_retained_text("abcdef");
    model.with_field_mut(|field| {
        assert_eq!(field.input.anchor(), 6);
        assert_eq!(field.input.selected_text().as_deref(), Some("abcdef"));
        field.input.set_selection(4, 1);
    });
    model.refresh_retained_text("é中!");
    model.with_field_mut(|field| {
        assert_eq!(field.input.anchor(), "é".len());
        assert_eq!(field.input.selected_text().as_deref(), Some("é"));
        field.input.set_caret("é".len(), false);
    });
    model.refresh_retained_text("abcdef");
    model.with_field_mut(|field| {
        assert_eq!(field.input.anchor(), 2);
        assert!(!field.input.has_selection());
    });

    assert!(Widget::<()>::clear_focus(&mut view));
    for value in ["", "unfocused"] {
        model.refresh_retained_text(value);
    }
    model.with_field_mut(|field| assert!(!field.input.has_selection()));
    drop(view);
    model.with_field_mut(|field| field.input.select_all());
    model.refresh_retained_text("unmounted");
    model.with_field_mut(|field| {
        assert!(!field.input.has_selection());
        assert_eq!(field.input.anchor(), field.input.text().len());
    });
}

impl TextInputChrome for SuggestionChrome {
    fn caption(&self) -> TextInputCaption<'_> {
        TextInputCaption::Label("fixture.suggestion")
    }

    fn style(&self, input: &TextInputModel) -> TextInputStyle {
        Chrome.style(input)
    }

    fn suggestions(&self, _: &TextInputModel) -> Option<Vec<TextInputSuggestion>> {
        Some(
            ["first", "fifth"]
                .into_iter()
                .map(|value| TextInputSuggestion {
                    value: value.into(),
                    tooltip: None,
                })
                .collect(),
        )
    }
}

#[test]
fn suggestion_result_applies_in_the_owner_callback_without_a_frame() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(SuggestionChrome, "fi".into(), false);
    let mut widget = TextInput::with_overlays(model.clone(), &queue.producer());
    widget.suggestion_popup.open(widget.rect, |_, _| true);
    widget.suggestion_actions.insert("first".into());
    widget.suggestion_actions.insert("fifth".into());

    let result = PopupResult::new(
        widget.suggestion_popup.source.clone(),
        PopupValue::Suggestion(1),
    );

    let update = Widget::<()>::handle_event(&mut widget, Event::PopupResult(&result));
    assert!(update.needs_redraw);
    assert_eq!(model.text(), "fifth");
    assert!(!widget.suggestion_popup.requested());
    // Undo history belongs to the portable engine's model.
    #[cfg(not(native_text))]
    {
        model.with_field_mut(|field| assert!(field.input.undo()));
        assert_eq!(model.text(), "fi");
    }
}

// The custom context menu exists only with the portable editing engine.
#[cfg(not(native_text))]
#[test]
fn context_result_edits_retained_unicode_selection_before_any_paint() {
    use crate::{PopupSourceId, text::editor::TextInputContextMenuAction};

    let (mut widget, model) = secret_widget();
    Widget::<()>::focus_first(&mut widget);
    model.with_field_mut(|field| field.input.set_selection(2, 6));
    widget.preserve_selection_on_next_blur = true;
    Widget::<()>::handle_event(&mut widget, Event::Focused(false));
    let original = model.text();
    render(&mut widget);
    render(&mut widget);

    assert_eq!(
        model.text(),
        original,
        "painting cannot deliver a pending edit"
    );

    let unrelated = PopupResult::new(
        PopupSourceId::new(),
        PopupValue::TextInput(TextInputContextMenuAction::Delete),
    );

    assert!(!Widget::<()>::handle_event(&mut widget, Event::PopupResult(&unrelated)).needs_redraw);

    let result = PopupResult::new(
        widget.editing.context_menu.clone(),
        PopupValue::TextInput(TextInputContextMenuAction::Delete),
    );

    assert!(Widget::<()>::handle_event(&mut widget, Event::PopupResult(&result)).needs_redraw);
    assert_eq!(model.text(), "é中");
    render(&mut widget);
    assert_eq!(model.text(), "é中");
    model.with_field_mut(|field| assert!(field.input.undo()));
    assert_eq!(model.text(), original);
}

impl TextInputChrome for Chrome {
    fn secret_visibility_label(&self, visible: bool) -> Option<&str> {
        Some(if visible { "Hide text" } else { "Show text" })
    }

    fn style(&self, _: &TextInputModel) -> TextInputStyle {
        theme::Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX)
    }
}

#[track_caller]
fn secret_widget() -> (TextInput<Chrome>, TextInputHandle<Chrome>) {
    let model = TextInputHandle::new(Chrome, "é🔒中".to_owned(), false);
    model.with_field_mut(|field| field.input.set_secret(true));
    (
        TextInput::with_overlays(model.clone(), &PopupCommandQueue::new().producer()),
        model,
    )
}

#[track_caller]
fn render(widget: &mut TextInput<Chrome>) -> Vec<u8> {
    let mut surface = surfaces::raster_n32_premul((320, 40)).unwrap();
    <TextInput<Chrome> as Widget>::render(
        widget,
        surface.canvas(),
        &FontContext::new(FontMgr::new()),
        320.0,
        40.0,
        RenderState {
            selection_active: true,
            caret_visible: true,
            pointer_position: Some(Point::new(305.0, 20.0)),
        },
    )
    .unwrap();
    surface.peek_pixels().unwrap().bytes().unwrap().to_vec()
}

#[test]
fn revealing_preserves_unicode_selection_undo_and_accessibility() {
    let (mut widget, model) = secret_widget();
    <TextInput<Chrome> as Widget>::focus_first(&mut widget);
    model.with_field_mut(|field| {
        field.input.set_selection(2, 6);
        field.input.replace_selection("🔑");
        field.input.set_selection(2, 6);
    });
    let hidden = render(&mut widget);
    let toggle = widget.trailing_button.as_ref().unwrap();
    assert!(toggle.button.visual_state().hovered);
    assert!(widget.layouts[0].text_bounds().right <= toggle.rect.left);

    assert_eq!(
        <TextInput<Chrome> as Widget>::cursor_icon(&widget),
        CursorIcon::Pointer
    );

    let accessibility = |widget: &TextInput<Chrome>| {
        let mut builder = AccessibilityBuilder::new("Test", widget.rect);
        let mut nodes = Vec::new();
        <TextInput<Chrome> as Widget>::append_accessibility(
            widget,
            &mut builder,
            &mut vec![],
            &mut nodes,
        );

        builder.finish(nodes).into_parts().0
    };

    let tree = accessibility(&widget);
    let input = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::PasswordInput)
        .unwrap();
    assert_eq!(input.1.value(), Some("●●●●"));

    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Button && node.label() == Some("Show text"))
    );

    let request = ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: NodeId(0),
        data: None,
    };

    <TextInput<Chrome> as Widget>::handle_accessibility_action(&mut widget, &[0], &request);
    let revealed = render(&mut widget);
    assert_ne!(hidden, revealed);
    model.with_field_mut(|field| {
        assert!(field.input.is_secret());
        assert!(field.input.is_secret_visible());
        assert_eq!(field.input.selected_text().as_deref(), Some("🔑"));
        assert_eq!(field.input.text(), "é🔑中");
    });
    let tree = accessibility(&widget);

    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::TextInput && node.value() == Some("é🔑中"))
    );

    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Button && node.label() == Some("Hide text"))
    );

    <TextInput<Chrome> as Widget>::handle_accessibility_action(&mut widget, &[0], &request);
    model.with_field_mut(|field| {
        assert!(!field.input.is_secret_visible());
        // Undo history belongs to the portable engine's model.
        #[cfg(not(native_text))]
        {
            assert!(field.input.undo());
            assert_eq!(field.input.text(), "é🔒中");
            assert!(!field.input.is_secret_visible());
        }
    });
}

#[cfg(not(native_text))]
#[test]
fn painting_the_custom_widget_publishes_the_focused_caret_bounds() {
    let (mut widget, model) = secret_widget();
    model.with_field_mut(|field| field.input.set_secret(false));
    assert!(Widget::<()>::focus_first(&mut widget));
    model.with_field_mut(|field| field.input.set_caret(0, false));
    render(&mut widget);

    // Exercise the same draw and tree-building entry points as a real frame.
    // The provider-only tests also construct unpainted or stale documents.
    let mut builder = AccessibilityBuilder::new("", widget.rect);
    let mut nodes = Vec::new();
    Widget::<()>::append_accessibility(&widget, &mut builder, &mut Vec::new(), &mut nodes);
    let tree = builder.finish(nodes).into_parts().0;
    let field = &tree
        .nodes
        .iter()
        .find(|(id, _)| *id == tree.focus)
        .unwrap()
        .1;
    let caret = field.text_selection().unwrap().focus;
    let run = &tree
        .nodes
        .iter()
        .find(|(id, _)| *id == caret.node)
        .unwrap()
        .1;
    assert!(run.bounds().unwrap().height() > 0.0);
    assert_eq!(caret.character_index, 0);
}

#[test]
fn masked_accessibility_hides_segmentation_and_selects_mask_positions() {
    let (mut widget, model) = secret_widget();

    for text in ["a b.c\nd!", "abcdefgh"] {
        model.with_field_mut(|field| field.input.set_text_and_reset_history(text.to_owned()));
        render(&mut widget);
        let mut builder = AccessibilityBuilder::new("Test", widget.rect);
        let mut nodes = Vec::new();
        <TextInput<Chrome> as Widget>::append_accessibility(
            &widget,
            &mut builder,
            &mut vec![],
            &mut nodes,
        );

        let tree = builder.finish(nodes).into_parts().0;
        let input = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::PasswordInput)
            .unwrap();
        assert_eq!(input.1.value(), Some("●●●●●●●●"));
        // No text runs derived from the underlying words or lines may escape
        // alongside the mask, even when the two values have different structure.
        let masks: String = input
            .1
            .children()
            .iter()
            .map(|id| {
                let run = &tree.nodes.iter().find(|(child, _)| child == id).unwrap().1;
                assert_eq!(run.role(), Role::TextRun);
                assert!(
                    run.character_lengths()
                        .iter()
                        .all(|&length| usize::from(length) == "●".len())
                );
                run.value().unwrap()
            })
            .collect();
        if !input.1.children().is_empty() {
            assert_eq!(masks, "●●●●●●●●");
        }
    }

    model.with_field_mut(|field| field.input.set_text_and_reset_history("aé中z".to_owned()));

    let request = ActionRequest {
        action: Action::SetTextSelection,
        target_tree: TreeId::ROOT,
        target_node: NodeId(0),
        data: Some(ActionData::SetTextSelection(accesskit::TextSelection {
            anchor: accesskit::TextPosition {
                node: NodeId(0),
                character_index: 1,
            },
            focus: accesskit::TextPosition {
                node: NodeId(0),
                character_index: 3,
            },
        })),
    };

    <TextInput<Chrome> as Widget>::handle_accessibility_action(&mut widget, &[], &request);
    model.with_field_mut(|field| {
        assert_eq!(field.input.selected_text().as_deref(), Some("é中"));
        field.input.replace_selection("");
        assert_eq!(field.input.text(), "az");
    });
}

#[test]
fn keyboard_focus_reaches_the_toggle_without_losing_selection() {
    let (mut widget, model) = secret_widget();
    <TextInput<Chrome> as Widget>::layout(
        &mut widget,
        &FontContext::new(FontMgr::new()),
        Rect::from_xywh(0.0, 0.0, 320.0, 40.0),
    )
    .unwrap();
    <TextInput<Chrome> as Widget>::focus_first(&mut widget);
    model.with_field_mut(|field| field.input.set_selection(2, 6));
    assert!(<TextInput<Chrome> as Widget>::advance_focus_within(
        &mut widget,
        false
    ));

    assert!(widget.trailing_button.as_ref().unwrap().button.has_focus());

    assert!(!<TextInput<Chrome> as Widget>::ime_allowed(&widget));
    assert!(<TextInput<Chrome> as Widget>::advance_focus_within(
        &mut widget,
        true
    ));
    assert!(<TextInput<Chrome> as Widget>::ime_allowed(&widget));
    model.with_field_mut(|field| assert_eq!(field.input.selected_text().as_deref(), Some("🔒")));
    assert!(<TextInput<Chrome> as Widget>::advance_focus_within(
        &mut widget,
        false
    ));
    assert!(!<TextInput<Chrome> as Widget>::advance_focus_within(
        &mut widget,
        false
    ));
    assert!(!<TextInput<Chrome> as Widget>::has_focus(&widget));
    assert!(<TextInput<Chrome> as Widget>::focus_last(&mut widget));

    assert!(widget.trailing_button.as_ref().unwrap().button.has_focus());

    model.with_field_mut(|field| field.input.set_secret(false));
    render(&mut widget);
    assert!(widget.trailing_button.is_none());
}

#[test]
fn password_toggle_owns_space_and_leaves_arrows_to_the_viewport() {
    use crate::{
        appearance::theme::{Appearance, Motion},
        interaction::events::{Key, KeyEvent, ModifiersState},
        widgets::{Column, ScrollViewport, Spacer},
    };

    let (field, model) = secret_widget();
    let bounds = Rect::from_wh(320.0, 80.0);
    let content = Column::<()>::new()
        .push(field)
        .push(Spacer::new(4.0 * bounds.height()));
    let style = Appearance::Dark.with_motion(Motion::Full).panel_style();
    let mut pane = ScrollViewport::new(style, content);
    pane.layout(&FontContext::new(FontMgr::new()), bounds)
        .unwrap();
    assert!(pane.focus_first());
    assert!(pane.advance_focus_within(false));

    let space = KeyEvent::press_for_tests(Key::Character(" ".into()));
    for (modifiers, visible) in [
        (ModifiersState::empty(), true),
        (ModifiersState::SHIFT, false),
    ] {
        pane.handle_event(Event::ModifiersChanged(modifiers));
        assert!(pane.handle_event(Event::KeyboardInput(&space)).key_handled);
        assert_eq!(
            model.with_field_mut(|field| field.input.is_secret_visible()),
            visible
        );
        assert!(!pane.frame_request().animation);
    }

    pane.handle_event(Event::ModifiersChanged(ModifiersState::empty()));
    let down = KeyEvent::press_for_tests(NamedKey::ArrowDown);
    pane.handle_event(Event::KeyboardInput(&down));
    assert!(pane.frame_request().animation);
}

#[test]
fn secret_button_layout_retains_state_without_sampling_input_style() {
    use crate::{
        appearance::theme::{Appearance, AppearanceHandle, LiveAppearance},
        interaction::events::{ElementState, Key, KeyEvent, KeyLocation, PhysicalKey},
        widgets::Event,
    };
    use std::{cell::Cell, rc::Rc};

    struct ExplicitChrome {
        appearance: AppearanceHandle,
        calls: Rc<Cell<usize>>,
    }
    impl TextInputChrome for ExplicitChrome {
        fn caption(&self) -> TextInputCaption<'_> {
            TextInputCaption::Label("module.key")
        }

        fn secret_visibility_label(&self, visible: bool) -> Option<&str> {
            Some(if visible {
                "module.hide"
            } else {
                "module.show"
            })
        }

        fn style(&self, _: &TextInputModel) -> TextInputStyle {
            self.calls.set(self.calls.get() + 1);
            self.appearance.get().text_input_style(FONT_SIZE_CONTROL)
        }
    }

    let fonts = FontContext::new(FontMgr::new());
    let mut owner = LiveAppearance::new(Appearance::Dark);
    let calls = Rc::new(Cell::new(0));

    let model = TextInputHandle::new(
        ExplicitChrome {
            appearance: owner.reader(),
            calls: calls.clone(),
        },
        String::new(),
        false,
    );

    model.with_field_mut(|field| field.input.set_secret(true));
    let mut widget = TextInput::with_overlays(model.clone(), &PopupCommandQueue::new().producer());
    // Match the existing secret-input viewport. Layout creates the interaction
    // child before first paint, without adding a caller style observation.
    let rect = Rect::from_wh(320.0, 40.0);
    Widget::<()>::layout(&mut widget, &fonts, rect).expect("the secret field lays out");
    assert_eq!(calls.get(), 0);

    let retained = ptr::from_ref(
        widget
            .trailing_button
            .as_deref()
            .expect("the secret field has its eye control"),
    );

    Widget::<()>::focus_first(&mut widget);
    model.with_field_mut(|field| {
        field.input.replace_selection("é🔒中");
        field.input.set_selection(2, 6);
    });
    assert!(Widget::<()>::advance_focus_within(&mut widget, false));
    assert!(!Widget::<()>::ime_allowed(&widget));
    owner.set(Appearance::Light);
    Widget::<()>::layout(&mut widget, &fonts, rect).expect("the retained field lays out");
    assert_eq!(calls.get(), 0);

    assert_eq!(
        retained,
        ptr::from_ref(
            widget
                .trailing_button
                .as_deref()
                .expect("layout retains the eye control")
        )
    );

    assert!(
        widget
            .trailing_button
            .as_ref()
            .expect("the eye control remains mounted")
            .button
            .has_focus()
    );

    let mut surface =
        surfaces::raster_n32_premul((320, 40)).expect("the bounded CPU surface allocates");
    Widget::<()>::draw(&mut widget, surface.canvas(), &fonts, false)
        .expect("the input and eye draw on CPU");
    // Painting may sample style as composition evolves. Input and accessibility
    // below must still avoid unnecessary style work outside painting.
    let style_observations = calls.get();

    assert!(
        style_observations > 0,
        "painting must observe the owner's current input style"
    );

    for logical_key in [Key::Named(NamedKey::Enter), Key::Character(" ".into())] {
        let event = KeyEvent {
            physical_key: PhysicalKey::Unidentified,
            logical_key: logical_key.clone(),
            text: None,
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            key_without_modifiers: logical_key,
            text_with_all_modifiers: None,
        };

        let before = model.with_field_mut(|field| field.input.is_secret_visible());
        let update = Widget::<()>::handle_event(&mut widget, Event::KeyboardInput(&event));
        assert!(update.needs_redraw && update.message.is_none());
        model.with_field_mut(|field| {
            assert_eq!(field.input.is_secret_visible(), !before);
            assert_eq!(field.input.selected_text().as_deref(), Some("🔒"));
        });
    }

    let mut builder = AccessibilityBuilder::new("fixture", rect);
    let mut nodes = Vec::new();
    Widget::<()>::append_accessibility(&widget, &mut builder, &mut Vec::new(), &mut nodes);
    let tree = builder.finish(nodes).into_parts().0;
    let button = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Button)
        .expect("the eye exposes its accessible action");
    assert_eq!(button.1.label(), Some("module.show"));
    assert_eq!(tree.focus, button.0);
    assert!(button.1.supports_action(Action::Click));
    // Undo history belongs to the portable engine's model.
    #[cfg(not(native_text))]
    model.with_field_mut(|field| {
        assert!(field.input.undo());
        assert!(field.input.text().is_empty());
        assert!(field.input.redo());
        assert_eq!(field.input.text(), "é🔒中");
        assert!(field.input.is_secret());
    });
    assert_eq!(calls.get(), style_observations);
}

// Containers clear focus before delivering a press. Exercise that complete
// route with a hidden native window, since MouseInput needs a popup owner.
#[cfg(target_os = "windows")]
#[test]
#[ignore = "requires a Windows desktop; run this test separately"]
fn secret_toggle_pointer_clicks() {
    use crate::{
        ClickSettings,
        interaction::events::{ElementState, MouseButton},
        platform::windowing::SurfaceRequirements,
        platform::windowing::test_support::{helper_window, with_event_loop},
        widgets::{Column, Event},
    };
    use dpi::PhysicalSize;
    use std::{cell::Cell, rc::Rc};

    let completed = Rc::new(Cell::new(false));
    let completion = completed.clone();

    with_event_loop(move |event_loop| {
        let window = crate::platform::windowing::handles::WindowHandle::new(helper_window(
            event_loop,
            PhysicalSize::new(320, 40),
            None,
            SurfaceRequirements::default(),
        ));
        let (widget, model) = secret_widget();
        let mut root: Column<()> = Column::new().push(widget);
        let mut surface = surfaces::raster_n32_premul((320, 40)).unwrap();
        let pointer = Some(Point::new(305.0, 20.0));
        root.render(
            surface.canvas(),
            &FontContext::new(FontMgr::new()),
            320.0,
            40.0,
            RenderState {
                selection_active: true,
                caret_visible: true,
                pointer_position: pointer,
            },
        )
        .unwrap();
        root.focus_first();
        model.with_field_mut(|field| field.input.set_selection(2, 6));

        let click = |root: &mut Column<()>, state, position| {
            root.handle_event(Event::MouseInput {
                click_settings: ClickSettings::SINGLE,
                state,
                button: MouseButton::Left,
                position,
                window: &window,
            });
        };

        for visible in [true, false] {
            click(&mut root, ElementState::Pressed, pointer);
            root.render(
                surface.canvas(),
                &FontContext::new(FontMgr::new()),
                320.0,
                40.0,
                RenderState {
                    selection_active: true,
                    caret_visible: true,
                    pointer_position: pointer,
                },
            )
            .unwrap();
            click(&mut root, ElementState::Released, pointer);
            root.render(
                surface.canvas(),
                &FontContext::new(FontMgr::new()),
                320.0,
                40.0,
                RenderState {
                    selection_active: true,
                    caret_visible: true,
                    pointer_position: pointer,
                },
            )
            .unwrap();
            assert!(root.ime_allowed());
            model.with_field_mut(|field| {
                assert_eq!(field.input.is_secret_visible(), visible);
                assert_eq!(field.input.selected_text().as_deref(), Some("🔒"));
                assert_eq!(field.input.text(), "é🔒中");
            });
        }

        click(&mut root, ElementState::Pressed, pointer);

        click(
            &mut root,
            ElementState::Released,
            Some(Point::new(200.0, 20.0)),
        );

        model.with_field_mut(|field| assert!(!field.input.is_secret_visible()));
        completion.set(true);
    });
    assert!(completed.get());
}

#[cfg(win32_backend)]
#[test]
fn an_already_applied_store_edit_uses_one_undo_entry_and_one_focus_interval() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "before".into(), false);
    let mut widget = TextInput::with_controller(
        model.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );
    assert!(Widget::<()>::focus_first(&mut widget));
    let token = Widget::<()>::editing(&widget).unwrap().target;

    model.with_field_mut(|f| f.input.replace_text("after"));
    let notification = native::Edit {
        target: native::EditTarget::Retained(token),
        value: None,
        command: None,
        composing: false,
        composition_changed: false,
    };
    assert!(notification.has_field_update());
    assert!(Widget::<()>::handle_event(&mut widget, Event::NativeText(&notification)).needs_redraw);
    model.with_field_mut(|f| {
        assert!(f.input.undo());
        assert_eq!(f.input.text(), "before");
        assert!(!f.input.can_undo());
    });

    assert!(Widget::<()>::clear_focus(&mut widget));
    assert!(Widget::<()>::focus_first(&mut widget));
    assert!(
        !Widget::<()>::handle_event(&mut widget, Event::NativeText(&notification)).needs_redraw
    );
}

#[cfg(win32_backend)]
#[test]
fn tsf_character_after_owner_confirmation_preserves_the_composed_syllable() {
    use crate::tsf::test_support::Document;
    for interim in [true, false] {
        let queue = PopupCommandQueue::new();
        let model = TextInputHandle::new(Chrome, "AZ".into(), false);
        let view = TextInput::with_controller(
            model.clone(),
            &queue.producer(),
            controller_without_clipboard(),
        );
        let mut field = RetainedTextInput::from_view(Rc::new(RefCell::new(view)));
        assert!(Widget::<()>::focus_first(&mut field));
        let doc = Document::attach(&Widget::<()>::editing(&field).unwrap()).unwrap();
        doc.write(move |e| {
            e.start_composition(1..1)?;
            e.replace(1..1, "가")?;
            if interim {
                e.select_interim(1..2)?;
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(doc.read(|e| e.selection()).unwrap(), 1..2);
        // TSF writes this mark inside a real edit session. Verify the widget
        // publishes the same document the Windows automation provider consumes.
        let bounds = Rect::from_wh(320.0, 50.0);
        let fonts = FontContext::new(FontMgr::new());
        Widget::<()>::layout(&mut field, &fonts, bounds).unwrap();
        let publication = || {
            let mut builder = AccessibilityBuilder::new("fixture", bounds);
            let mut nodes = Vec::new();
            Widget::<()>::append_accessibility(&field, &mut builder, &mut Vec::new(), &mut nodes);
            builder.finish(nodes).into_physical_parts(1.0)
        };
        let (tree, _, mark) = publication();
        let mark = mark.composition.unwrap();
        assert_eq!((mark.text.as_str(), mark.range), ("가", 1..2));
        let tree = accesskit_consumer::Tree::new(tree, true);
        let focused = tree.state().focus().unwrap();
        assert_eq!(focused.raw_value(), Some("AZ"));
        assert_eq!(focused.document_range().text(), "A가Z");
        // An independent character confirms the mark first. Both a Korean
        // interim character and an IME's selected conversion clause cease
        // to be selections when the application confirms them.
        doc.character(u16::from(b'x')).unwrap();
        assert_eq!(model.text(), "A가xZ");
        assert!(publication().2.composition.is_none());
        assert_eq!(doc.read(|e| e.selection()).unwrap(), 3..3);
    }
}

#[cfg(win32_backend)]
#[test]
fn tsf_composition_survives_horizontal_caret_scrolling() {
    // Preserve committed text on both sides of the mark; losing the document
    // during paint used to let the next keystroke replace the whole reading.
    let (mut field, model, doc) = tsf_clause_field();
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(96.0, 50.0);
    Widget::<()>::layout(&mut field, &fonts, bounds).unwrap();
    let mut surface = surfaces::raster_n32_premul((96, 50)).unwrap();
    let mut end = 1;
    doc.write(|e| e.start_composition(1..1)).unwrap();
    for reading in [
        "わ",
        "わたしはにほんごをはなし",
        "わたしはにほんごをはなします",
    ] {
        let next = 1 + reading.encode_utf16().count() as i32;
        doc.write(move |e| {
            e.replace(1..end, reading)?;
            e.set_caret(next)
        })
        .unwrap();
        Widget::<()>::draw(&mut field, surface.canvas(), &fonts, true).unwrap();
        model.with_field_mut(|f| {
            assert_eq!(f.input.horizontal_scroll() > 0.0, reading != "わ");
            assert_eq!(f.input.text(), "X🌲京都");
        });
        doc.field_changed()
            .expect("painting must keep the marked TSF document connected");
        assert!(doc.layout_changed((0, 0), 1.0).unwrap());
        assert_eq!(doc.read(move |e| e.text(1..next)).unwrap(), reading);
        assert_eq!(doc.read(|e| e.selection()).unwrap(), next..next);
        let (caret, _) = doc.read(move |e| e.bounds(next..next)).unwrap();
        assert!(
            caret.left >= 0 && caret.right > caret.left && caret.right <= 96,
            "{caret:?}"
        );
        end = next;
    }

    // Move only the paragraph origin while the caret is still in view. TSF
    // must receive the new range geometry even without a text or selection edit.
    let (before, _) = doc.read(move |e| e.bounds(end..end)).unwrap();
    model.with_field_mut(|f| {
        f.input
            .set_horizontal_scroll(f.input.horizontal_scroll() + 4.0)
    });
    Widget::<()>::draw(&mut field, surface.canvas(), &fonts, true).unwrap();
    assert!(doc.layout_changed((0, 0), 1.0).unwrap());
    assert!(!doc.layout_changed((0, 0), 1.0).unwrap());
    let (after, _) = doc.read(move |e| e.bounds(end..end)).unwrap();
    assert_eq!(after.left, before.left - 4);

    doc.write(|e| e.end_composition()).unwrap();
    assert_eq!(model.text(), "Xわたしはにほんごをはなします🌲京都");
}

#[cfg(win32_backend)]
#[test]
fn tsf_arrows_move_the_visible_clause_without_changing_text_or_selection() {
    use crate::text::editor::composition::{Cursor, Underline};
    let (mut field, model, doc) = tsf_clause_field();
    doc.write(|e| e.start_composition(1..5)).unwrap();
    let caret = doc.read(|e| e.selection()).unwrap();
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(320.0, 50.0);
    Widget::<()>::layout(&mut field, &fonts, bounds).unwrap();
    let mut painted = Vec::new();
    for first in [true, false, true] {
        doc.write(move |e| {
            e.decorate(1..3, first)?;
            e.decorate(3..5, !first)
        })
        .unwrap();
        model.with_field_mut(|f| {
            let preedit = f.input.preedit().unwrap();
            assert_eq!(f.input.text(), "X🌲京都");
            assert_eq!(preedit.text, "🌲京都");
            assert_eq!(preedit.cursor, Cursor::Caret(0));
            assert_eq!(preedit.clauses.len(), 2);
            let active = &preedit.clauses[usize::from(!first)];
            assert!(active.style.bold);
            assert_eq!(active.style.underline, Underline::Solid);
            assert_eq!(
                preedit.clauses[usize::from(first)].style.underline,
                Underline::Dot
            );
        });
        assert_eq!(doc.read(|e| e.selection()).unwrap(), caret);

        // A correct store update alone cannot prove the user sees the clause.
        // Look for the provider's target underline in each actual raster frame.
        let mut surface = surfaces::raster_n32_premul((320, 50)).unwrap();
        Widget::<()>::draw(&mut field, surface.canvas(), &fonts, true).unwrap();
        let pixels = surface.peek_pixels().unwrap();
        let mut columns = pixels
            .bytes()
            .unwrap()
            .chunks_exact(pixels.row_bytes())
            .flat_map(|row| row.as_chunks::<4>().0.iter().enumerate())
            .filter_map(|(x, &[r, g, b, _])| (r > 170 && b > 170 && g < 80).then_some(x));
        let x = columns
            .next()
            .expect("the active clause has a painted magenta underline");
        painted.push(columns.fold((x, x), |(left, right), x| (left.min(x), right.max(x))));
    }
    assert!(painted[0].1 < painted[1].0, "{painted:?}");
    assert_eq!(painted[0], painted[2]);
    // The second clause normally requests dots. Blink overrides that pattern
    // when the processor selects this exact span as an interim character.
    doc.write(|e| {
        // The SDK accepts the interim flag only for one character.
        e.decorate(4..5, true)?;
        e.select_interim(3..4)
    })
    .unwrap();
    model.with_field_mut(|f| {
        assert_eq!(
            f.input.preedit().unwrap().clauses[1].style.underline,
            Underline::Solid
        );
    });
    // TSF still owns the interim range, but the field shows a blinking caret
    // after that character, just as Blink does for Microsoft Korean IME.
    assert_eq!(doc.read(|e| e.selection()).unwrap(), 3..4);
    model.with_field_mut(|f| assert_eq!(f.input.preedit().unwrap().cursor, Cursor::Caret(7)));
    painted_caret_at(&mut field, &fonts, &doc, 4);
    doc.write(|e| e.end_composition()).unwrap();
    model.with_field_mut(|f| assert!(f.input.preedit().is_none()));
    // A processor that ends its own mark also releases its interim character.
    assert_eq!(doc.read(|e| e.selection()).unwrap(), 4..4);
}

#[cfg(win32_backend)]
#[test]
fn tsf_unresolved_display_attributes_preserve_each_clause() {
    use crate::text::editor::composition::Underline;

    let (_field, model, doc) = tsf_clause_field();
    doc.write(|e| e.start_composition(1..5)).unwrap();
    // Before the service assigns attributes, the whole mark has one thin line.
    model.with_field_mut(|f| {
        let preedit = f.input.preedit().unwrap();
        assert_eq!(preedit.clauses.len(), 1);
        assert_eq!(preedit.clauses[0].range, 0..preedit.text.len());
        assert_eq!(preedit.clauses[0].style.underline, Underline::Solid);
    });

    // Distinct atoms expose two ranges through the real TSF property. Neither
    // has a display provider in this fixture, so only their boundary differs.
    doc.write(|e| {
        e.set_display_atom(1..3, i32::MAX - 1)?;
        e.set_display_atom(3..5, i32::MAX)
    })
    .unwrap();
    model.with_field_mut(|f| {
        let preedit = f.input.preedit().unwrap();
        let [first, second] = preedit.clauses.as_slice() else {
            panic!("each native range must retain its own default marker");
        };
        assert_eq!(first.range, 0..4);
        assert_eq!(second.range, 4..preedit.text.len());
        assert_eq!(first.style, second.style);
        assert_eq!(first.style.underline, Underline::Solid);
        assert!(!first.style.bold);
    });
}

#[cfg(win32_backend)]
#[track_caller]
fn tsf_clause_field() -> (
    RetainedTextInput<Chrome>,
    TextInputHandle<Chrome>,
    crate::tsf::test_support::Document,
) {
    use crate::tsf::test_support::Document;
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "X🌲京都".into(), false);
    let view = TextInput::with_controller(
        model.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );
    let mut field = RetainedTextInput::from_view(Rc::new(RefCell::new(view)));
    assert!(Widget::<()>::focus_first(&mut field));
    model.with_field_mut(|f| f.input.set_selection(1, 1));
    let editing = Widget::<()>::editing(&field).unwrap();
    let doc = Document::with_clause_fixture(&editing).unwrap();
    (field, model, doc)
}

#[cfg(win32_backend)]
#[test]
fn tsf_caret_blinks_at_the_service_selection_with_a_target_clause() {
    let (mut field, model, doc) = tsf_clause_field();
    let fonts = FontContext::new(FontMgr::new());
    Widget::<()>::layout(&mut field, &fonts, Rect::from_wh(320.0, 50.0)).unwrap();

    // ACP counts UTF-16 units. The first marked range starts before 🌲,
    // the second contains only 京 and has two distinct insertion points.
    for (span, positions) in [
        (1..5, &[(1, 0), (3, 4), (4, 7), (5, 10)][..]),
        (3..4, &[(3, 0), (4, 3)][..]),
    ] {
        doc.write(move |e| {
            e.start_composition(span.clone())?;
            e.decorate(span, true)
        })
        .unwrap();
        let mut previous = None;
        for &(acp, byte) in positions {
            doc.write(move |e| e.set_caret(acp)).unwrap();
            model.with_field_mut(|f| {
                let preedit = f.input.preedit().unwrap();
                assert_eq!(preedit.cursor.offset(), byte);
                assert!(preedit.clauses[0].style.target);
            });

            // Only the ordinary blink phase changes between these frames.
            // The clause underline and all glyphs must stay painted in both.
            let left = painted_caret_at(&mut field, &fonts, &doc, acp);
            assert!(previous.is_none_or(|x| x < left));
            previous = Some(left);
        }
        doc.write(|e| e.end_composition()).unwrap();
    }
}

#[cfg(win32_backend)]
#[track_caller]
fn painted_caret_at(
    field: &mut RetainedTextInput<Chrome>,
    fonts: &FontContext,
    doc: &crate::tsf::test_support::Document,
    acp: i32,
) -> usize {
    let pixels = [false, true].map(|visible| {
        let mut surface = surfaces::raster_n32_premul((320, 50)).unwrap();
        Widget::<()>::draw(field, surface.canvas(), fonts, visible).unwrap();
        let frame = surface.peek_pixels().unwrap();
        assert_eq!(frame.row_bytes(), 320 * 4);
        frame.bytes().unwrap().to_vec()
    });
    let mut changed = pixels[0]
        .as_chunks::<4>()
        .0
        .iter()
        .zip(pixels[1].as_chunks::<4>().0)
        .enumerate()
        .filter_map(|(i, (off, on))| (off != on).then_some(i % 320));
    let first = changed.next().expect("a blinking caret");
    let (left, right) = changed.fold((first, first), |(left, right), x| {
        (left.min(x), right.max(x))
    });
    let (extent, _) = doc.read(move |e| e.bounds(acp..acp)).unwrap();
    assert!(extent.right > extent.left, "{extent:?}");
    assert!(
        left.abs_diff(extent.left as usize) <= 1,
        "{left}, {extent:?}"
    );
    assert!(right <= extent.right as usize, "{right}, {extent:?}");
    left
}
