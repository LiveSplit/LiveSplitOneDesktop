//! Native activation versus logical text focus through real widget containers.
//!
//! These clipboard-free tests own their fields and event sequences. They exercise
//! text-service commits and popup results without native windows or a display.

use crate::{
    AccessibilityBuilder, FontContext, PopupCommandQueue, PopupResult, PopupValue,
    appearance::theme::{Appearance, FONT_SIZE_TEXT_BOX},
    graphics::{Point, Rect, surfaces, text::FontMgr},
    interaction::events::{
        ElementState, Key, KeyCode, KeyEvent, KeyLocation, NamedKey, PhysicalKey,
    },
    popup::PopupCommand,
    text::editor::{
        TextInput as Model, TextInputCaption, TextInputStyle, TextInputSuggestion,
        controller_without_clipboard,
    },
    widgets::{
        CollapsibleHandle, CollapsibleSection, CollapsibleSectionStyle, Column, Event, IconStyle,
        Insets, Row, TableViewport, TableViewportColors, TextBlock, TextInputActionLabels, Widget,
        controls::text_input::{
            TextInput, TextInputChrome, TextInputHandle, chrome::trailing_button::TrailingButton,
        },
    },
};
use accesskit::{
    Action, ActionData, ActionRequest, NodeId, Role, TextPosition, TextSelection, TreeId,
};
use std::{cell::Cell, rc::Rc};

struct Chrome;

impl TextInputChrome for Chrome {
    fn secret_visibility_label(&self, _visible: bool) -> Option<&str> {
        Some("fixture")
    }

    fn style(&self, _: &Model) -> TextInputStyle {
        Appearance::Dark.text_input_style(FONT_SIZE_TEXT_BOX)
    }
}

fn letter() -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Code(KeyCode::KeyX),
        logical_key: Key::Character("x".into()),
        text: Some("x".into()),
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text_with_all_modifiers: Some("x".into()),
        key_without_modifiers: Key::Character("x".into()),
    }
}

// Typing and IME commits edit through the portable engine.
#[cfg(not(native_text))]
#[test]
fn palette_commit_retains_target_selection_and_subsequent_typing_through_containers() {
    use crate::interaction::events::{Ime, ModifiersState};

    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "é old 中".into(), false);
    let sibling = TextInputHandle::new(Chrome, "untouched".into(), false);

    let input = TextInput::with_controller(
        model.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    let other = TextInput::with_controller(
        sibling.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    let mut root: Column<()> = Column::new().push(Row::new().push(input)).push(other);
    assert!(root.focus_first());
    model.with_field_mut(|field| {
        field.input.set_selection(3, 6);
        field.input.set_preedit("한".into(), Some((3, 3)));
    });
    let target = root.editing().unwrap().target;
    root.handle_event(Event::ModifiersChanged(ModifiersState::META));

    root.handle_event(Event::WindowFocused(false));
    assert!(root.ime_allowed());
    assert!(target.matches(&root.editing().unwrap().target));
    model.with_field_mut(|field| {
        assert_eq!(field.input.selection_range(), 3..6);
        assert!(field.input.has_active_preedit());
    });

    root.handle_event(Event::Ime(Ime::Enabled));
    root.handle_event(Event::Ime(Ime::Preedit(String::new(), None)));
    root.handle_event(Event::Ime(Ime::Commit("😀".into())));
    assert_eq!(model.text(), "é 😀 中");
    assert_eq!(sibling.text(), "untouched");

    root.handle_event(Event::WindowFocused(true));
    assert!(target.matches(&root.editing().unwrap().target));
    root.handle_event(Event::KeyboardInput(&letter()));
    assert_eq!(model.text(), "é 😀x 中");

    root.handle_event(Event::Focused(false));
    assert!(!root.ime_allowed());
    assert!(!target.is_live());
    root.handle_event(Event::Ime(Ime::Commit("discarded".into())));
    assert_eq!(model.text(), "é 😀x 中");
}

// The custom context menu exists only with the portable editing engine.
#[cfg(not(native_text))]
#[test]
fn context_menu_handoff_preserves_selection_and_explicit_blur_still_ends_focus() {
    use crate::text::editor::TextInputContextMenuAction;

    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "é old 中".into(), false);

    let mut input = TextInput::with_controller(
        model.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    assert!(Widget::<()>::focus_first(&mut input));
    model.with_field_mut(|field| field.input.set_selection(3, 6));
    let target = Widget::<()>::editing(&input).unwrap().target;
    input.preserve_selection_on_next_blur = true;

    Widget::<()>::handle_event(&mut input, Event::WindowFocused(false));
    assert!(!input.window_active);
    assert!(Widget::<()>::ime_allowed(&input));
    assert!(target.is_live());
    model.with_field_mut(|field| assert_eq!(field.input.selection_range(), 3..6));

    let result = PopupResult::new(
        input.editing.context_menu.clone(),
        PopupValue::TextInput(TextInputContextMenuAction::Delete),
    );

    Widget::<()>::handle_event(&mut input, Event::PopupResult(&result));
    assert_eq!(model.text(), "é  中");
    Widget::<()>::handle_event(&mut input, Event::WindowFocused(true));
    assert!(input.window_active);
    assert!(target.is_live());

    // A canceled second menu retains the current selection too. Its native
    // handoff must not leave a stale request to preserve a later explicit blur.
    model.with_field_mut(|field| field.input.set_selection(0, 2));
    input.preserve_selection_on_next_blur = true;
    Widget::<()>::handle_event(&mut input, Event::WindowFocused(false));
    Widget::<()>::handle_event(&mut input, Event::WindowFocused(true));
    model.with_field_mut(|field| assert_eq!(field.input.selection_range(), 0..2));
    Widget::<()>::handle_event(&mut input, Event::Focused(false));
    assert!(!target.is_live());
    assert!(!Widget::<()>::has_focus(&input));
    model.with_field_mut(|field| assert!(!field.input.has_selection()));
}

#[test]
fn suggestion_menu_activation_keeps_the_menu_and_its_insertion_target() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "typed".into(), false);

    let mut input = TextInput::with_controller(
        model.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    assert!(Widget::<()>::focus_first(&mut input));
    let target = Widget::<()>::editing(&input).unwrap().target;
    // Publication has already succeeded. Native activation arrives later and
    // must not publish a close for the menu that is taking the owner's focus.
    input.suggestion_popup.open(input.rect, |_, _| true);
    let action = input.suggestion_actions.insert("chosen".into());
    Widget::<()>::handle_event(&mut input, Event::WindowFocused(false));
    assert!(target.is_live());
    let commands = queue.drain();
    let closes_menu = commands.iter().any(|command| {
        matches!(command,
        PopupCommand::Close { source_id } if source_id.matches(&input.suggestion_popup.source))
    });

    assert!(
        !closes_menu,
        "native activation queued a close for the open suggestion menu"
    );

    assert!(input.suggestion_popup.requested());

    // Suggestions with descriptions open as a menu, which reports the
    // accepted row as a menu action rather than as a list index.
    let result = PopupResult::new(
        input.suggestion_popup.source.clone(),
        PopupValue::Menu(action),
    );

    Widget::<()>::handle_event(&mut input, Event::PopupResult(&result));
    assert_eq!(model.text(), "chosen");
    assert!(target.is_live());
    assert!(!input.suggestion_popup.requested());
}

#[test]
fn explicit_suggestion_field_blur_closes_the_menu_and_ends_editing() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "typed".into(), false);
    let mut input =
        TextInput::with_controller(model, &queue.producer(), controller_without_clipboard());
    assert!(Widget::<()>::focus_first(&mut input));
    let target = Widget::<()>::editing(&input).unwrap().target;
    input.suggestion_popup.open(input.rect, |_, _| true);
    Widget::<()>::handle_event(&mut input, Event::Focused(false));
    assert!(!input.suggestion_popup.requested());

    assert!(
        !target.is_live(),
        "closing a suggestion menu must not skip logical field blur"
    );

    assert!(!Widget::<()>::has_focus(&input));
}

#[test]
fn activation_does_not_focus_an_untouched_text_field() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, String::new(), false);
    let mut input =
        TextInput::with_controller(model, &queue.producer(), controller_without_clipboard());

    for active in [false, true, false, true] {
        Widget::<()>::handle_event(&mut input, Event::WindowFocused(active));
        assert!(!Widget::<()>::has_focus(&input));
        assert!(!Widget::<()>::ime_allowed(&input));
        assert_eq!(input.window_active, active);
    }
}

#[test]
fn only_visible_painted_text_continues_a_focused_edit() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "fixture".into(), false);
    model.with_field_mut(|field| field.input.set_secret(true));
    let mut input =
        TextInput::with_controller(model, &queue.producer(), controller_without_clipboard());
    let fonts = FontContext::new(FontMgr::new());
    let bounds = Rect::from_wh(200.0, 40.0);
    let mut surface = surfaces::raster_n32_premul((200, 40)).unwrap();
    let text = Point::new(60.0, 20.0);
    Widget::<()>::layout(&mut input, &fonts, bounds).unwrap();
    Widget::<()>::draw(&mut input, surface.canvas(), &fonts, false).unwrap();
    assert!(!Widget::<()>::contains_focused_text(&input, text));

    assert!(Widget::<()>::focus_first(&mut input));
    assert!(Widget::<()>::contains_focused_text(&input, text));
    let button = input.trailing_button.as_ref().unwrap().rect.center();
    assert!(!Widget::<()>::contains_focused_text(&input, button));

    // Clipping does not move the field, so the previous paint is still valid
    // but only the visible part can receive a caret press.
    Widget::<()>::set_viewport(&mut input, Rect::from_xywh(80.0, 0.0, 100.0, 40.0));
    assert!(!Widget::<()>::contains_focused_text(&input, text));
    let visible = Point::new(100.0, 20.0);
    assert!(Widget::<()>::contains_focused_text(&input, visible));

    // A scrolled field may move without being painted. Its old hit geometry
    // must not keep a draft focused under the next row.
    Widget::<()>::layout(&mut input, &fonts, Rect::from_xywh(0.0, 5.0, 200.0, 40.0)).unwrap();
    assert!(!Widget::<()>::contains_focused_text(&input, visible));
}

#[test]
fn deactivation_cancels_secret_button_release_without_blurring_the_text() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "é🔒中".into(), false);
    model.with_field_mut(|field| field.input.set_secret(true));

    let mut input = TextInput::with_controller(
        model.clone(),
        &queue.producer(),
        controller_without_clipboard(),
    );

    assert!(Widget::<()>::focus_first(&mut input));
    let mut toggle = TrailingButton::visibility().unwrap();
    toggle.pointer_pressed = true;
    input.trailing_button = Some(Box::new(toggle));

    Widget::<()>::handle_event(&mut input, Event::WindowFocused(false));
    assert!(!input.trailing_button.as_ref().unwrap().pointer_pressed);
    assert!(Widget::<()>::ime_allowed(&input));
    model.with_field_mut(|field| {
        assert!(!field.input.is_secret_visible());
        assert!(field.input.has_selection());
    });
}

#[test]
fn accessible_suggestion_action_transfers_keyboard_and_ime_focus_through_containers() {
    // One raster pixel per logical point; both labeled fields fit without
    // clipping, so the regression exercises routing rather than visibility.
    const SURFACE_SIZE: (i32, i32) = (400, 220);
    const ACTION_LABEL: &str = "fixture.suggestions";

    struct Suggestions;

    impl TextInputChrome for Suggestions {
        fn caption(&self) -> TextInputCaption<'_> {
            TextInputCaption::Label("fixture.target")
        }

        fn style(&self, input: &Model) -> TextInputStyle {
            Chrome.style(input)
        }

        fn suggestions(&self, _: &Model) -> Option<Vec<TextInputSuggestion>> {
            Some(vec![TextInputSuggestion {
                value: "fixture.choice".into(),
                tooltip: None,
            }])
        }
    }

    // Table headers and bodies have their own routing boundary. Both must
    // reconcile a subcontrol's resulting focus just like nested collections.
    enum Container {
        Nested,
        TableHeader,
        TableBody,
    }

    for container in [
        Container::Nested,
        Container::TableHeader,
        Container::TableBody,
    ] {
        let queue = PopupCommandQueue::new();
        let first = TextInputHandle::new(Chrome, "first".into(), false);
        let second = TextInputHandle::new(Suggestions, "second".into(), false);
        first.with_field_mut(|field| field.input.set_caret(field.input.text().len(), false));
        second.with_field_mut(|field| field.input.set_caret(field.input.text().len(), false));
        let initial = TextInput::with_controller(
            first.clone(),
            &queue.producer(),
            controller_without_clipboard(),
        );
        let target = TextInput::with_controller(
            second.clone(),
            &queue.producer(),
            controller_without_clipboard(),
        )
        .with_action_tooltips(
            TextInputActionLabels {
                increment: "fixture.increment",
                decrement: "fixture.decrement",
                suggestions: ACTION_LABEL,
            },
            Appearance::Dark.tooltip_style(),
        );
        let colors = || TableViewportColors {
            fill: crate::graphics::Color::TRANSPARENT,
            border: crate::graphics::Color::TRANSPARENT,
        };
        let mut root: Box<dyn Widget<()>> = match container {
            Container::Nested => Box::new(
                Column::new()
                    .push(Row::new().push(initial))
                    .push(Row::new().push(target)),
            ),
            Container::TableHeader => Box::new(TableViewport::new(
                Appearance::Dark.panel_style(),
                SURFACE_SIZE.0 as f32,
                target,
                initial,
                colors,
            )),
            Container::TableBody => Box::new(TableViewport::new(
                Appearance::Dark.panel_style(),
                SURFACE_SIZE.0 as f32,
                initial,
                target,
                colors,
            )),
        };
        // Begin in the other editor even when the target is the fixed table header.
        assert!(if matches!(container, Container::TableHeader) {
            root.focus_last()
        } else {
            root.focus_first()
        });
        let previous_target = root.editing().unwrap().target;

        // Use the published action route from actual field geometry, rather than
        // assuming that activating a subcontrol is an explicit Focus request.
        let fonts = FontContext::new(FontMgr::new());
        let bounds = Rect::from_wh(SURFACE_SIZE.0 as f32, SURFACE_SIZE.1 as f32);
        let mut surface = surfaces::raster_n32_premul(SURFACE_SIZE).unwrap();
        root.layout(&fonts, bounds).unwrap();
        root.draw(surface.canvas(), &fonts, false).unwrap();
        let mut builder = AccessibilityBuilder::new("fixture.window", bounds);
        let mut nodes = Vec::new();
        root.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
        let (tree, paths) = builder.finish(nodes).into_parts();
        let action_id = tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Button && node.label() == Some(ACTION_LABEL))
            .unwrap()
            .0;
        let update = root.handle_accessibility_action(
            &paths[&action_id],
            &ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: action_id,
                data: None,
            },
        );
        assert!(update.needs_redraw);
        assert!(!previous_target.is_live());
        assert!(!previous_target.matches(&root.editing().unwrap().target));

        // Typing shows where keyboard and IME focus went. A native editor
        // receives its keys itself, so only the portable engine can probe it.
        #[cfg(not(native_text))]
        {
            use crate::interaction::events::Ime;

            root.handle_event(Event::KeyboardInput(&letter()));
            root.handle_event(Event::Ime(Ime::Commit("한".into())));
            assert_eq!(first.text(), "first");
            assert_eq!(second.text(), "secondx한");
        }
    }
}

#[test]
fn accessible_section_content_focus_stops_header_keyboard_activation() {
    // Logical points: the disclosure row and its one text field remain visible.
    const SIZE: (f32, f32) = (400.0, 220.0);

    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, String::new(), false);
    let expanded = CollapsibleHandle::new(true);
    let mut section: CollapsibleSection<()> = CollapsibleSection::with_style(
        "fixture.section",
        expanded.clone(),
        TextBlock::new("fixture.header", Appearance::Dark.body_text_style()),
        TextInput::with_controller(
            model.clone(),
            &queue.producer(),
            controller_without_clipboard(),
        ),
        CollapsibleSectionStyle {
            button_style: Appearance::Dark.button_style(),
            icon_style: IconStyle::default(),
            header_spacing: 0.0,
            content_padding: Insets::default(),
        },
    );

    let bounds = Rect::from_wh(SIZE.0, SIZE.1);
    section
        .layout(&FontContext::new(FontMgr::new()), bounds)
        .unwrap();

    assert!(section.focus_first());
    let header_rect = section.focused_rect();
    assert!(section.editing().is_none());

    let mut builder = AccessibilityBuilder::new("fixture.window", bounds);
    let mut nodes = Vec::new();
    section.append_accessibility(&mut builder, &mut Vec::new(), &mut nodes);
    let (tree, paths) = builder.finish(nodes).into_parts();
    let input_id = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::TextInput)
        .unwrap()
        .0;

    let request = ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node: input_id,
        data: None,
    };

    let update = section.handle_accessibility_action(&paths[&input_id], &request);
    assert!(update.needs_redraw);
    let target = section.editing().unwrap().target;

    let space = KeyEvent {
        physical_key: PhysicalKey::Code(KeyCode::Space),
        logical_key: Key::Character(" ".into()),
        text: Some(" ".into()),
        text_with_all_modifiers: Some(" ".into()),
        key_without_modifiers: Key::Character(" ".into()),
        ..letter()
    };

    section.handle_event(Event::KeyboardInput(&space));
    assert!(expanded.get(), "Space belongs to the content editor");
    // The portable engine types it; a native editor receives keys itself.
    #[cfg(not(native_text))]
    assert_eq!(model.text(), " ");
    assert_ne!(section.focused_rect(), header_rect);

    let enter = KeyEvent {
        physical_key: PhysicalKey::Code(KeyCode::Enter),
        logical_key: Key::Named(NamedKey::Enter),
        text: Some("\r".into()),
        text_with_all_modifiers: Some("\r".into()),
        key_without_modifiers: Key::Named(NamedKey::Enter),
        ..letter()
    };

    section.handle_event(Event::KeyboardInput(&enter));
    assert!(expanded.get(), "Enter must not reactivate the old heading");
    // As above, only the portable engine commits the composition here.
    #[cfg(not(native_text))]
    {
        use crate::interaction::events::Ime;

        section.handle_event(Event::Ime(Ime::Commit("한".into())));
        assert_eq!(model.text(), " 한");
    }
    assert!(target.matches(&section.editing().unwrap().target));

    // A stale inner path is declined by the actual text field. Reconciliation
    // must observe the result instead of evicting the heading before dispatch.
    assert!(section.focus_first());
    assert!(!target.is_live());
    let update = section.handle_accessibility_action(&[1, usize::MAX], &request);
    assert!(!update.needs_redraw);
    assert_eq!(section.focused_rect(), header_rect);
    assert!(section.editing().is_none());
}

#[test]
fn actions_on_a_focused_editor_do_not_blur_unfocused_siblings() {
    const UPDATED: &str = "fixture.updated";

    enum Boundary {
        Collection,
        TableHeader,
        TableBody,
    }

    struct BlurChrome(Rc<Cell<usize>>);

    impl TextInputChrome for BlurChrome {
        fn caption(&self) -> TextInputCaption<'_> {
            TextInputCaption::Label("fixture.other")
        }

        fn style(&self, input: &Model) -> TextInputStyle {
            Chrome.style(input)
        }

        fn on_blur(&mut self, _: &mut Model) -> bool {
            self.0.set(self.0.get() + 1);
            false
        }
    }

    for boundary in [
        Boundary::Collection,
        Boundary::TableHeader,
        Boundary::TableBody,
    ] {
        let queue = PopupCommandQueue::new();
        let blurs = Rc::new(Cell::new(0));
        let model = TextInputHandle::new(Chrome, String::new(), false);
        let other = TextInputHandle::new(BlurChrome(blurs.clone()), "other".into(), false);
        let target = TextInput::with_controller(
            model.clone(),
            &queue.producer(),
            controller_without_clipboard(),
        );

        let sibling = TextInput::with_controller(
            other.clone(),
            &queue.producer(),
            controller_without_clipboard(),
        );

        let colors = || TableViewportColors {
            fill: crate::graphics::Color::TRANSPARENT,
            border: crate::graphics::Color::TRANSPARENT,
        };

        // No layout is needed: these are model actions on the declared leaf
        // paths, independent of paint geometry or native accessibility IDs.
        let path: &[usize] = if matches!(boundary, Boundary::TableBody) {
            &[1]
        } else {
            &[0]
        };

        let mut root: Box<dyn Widget<()>> = match boundary {
            Boundary::Collection => Box::new(Column::new().push(target).push(sibling)),
            Boundary::TableHeader => Box::new(TableViewport::new(
                Appearance::Dark.panel_style(),
                0.0,
                target,
                sibling,
                colors,
            )),
            Boundary::TableBody => Box::new(TableViewport::new(
                Appearance::Dark.panel_style(),
                0.0,
                sibling,
                target,
                colors,
            )),
        };

        assert!(if matches!(boundary, Boundary::TableBody) {
            root.focus_last()
        } else {
            root.focus_first()
        });

        let target = root.editing().unwrap().target;
        let position = TextPosition {
            node: NodeId(0),
            character_index: UPDATED.len(),
        };

        let actions = [
            (Action::Focus, None),
            (Action::SetValue, Some(ActionData::Value(UPDATED.into()))),
            (
                Action::SetTextSelection,
                Some(ActionData::SetTextSelection(TextSelection {
                    anchor: position,
                    focus: position,
                })),
            ),
        ];

        for (action, data) in actions {
            root.handle_accessibility_action(
                path,
                &ActionRequest {
                    action,
                    target_tree: TreeId::ROOT,
                    target_node: NodeId(0),
                    data,
                },
            );

            assert_eq!(
                blurs.get(),
                0,
                "an unrelated field must not receive on_blur"
            );
            assert!(target.matches(&root.editing().unwrap().target));
            assert_eq!(other.text(), "other");
        }

        assert_eq!(model.text(), UPDATED);
    }
}
