//! Native activation versus logical text focus through real widget containers.
//!
//! These clipboard-free tests own their fields and event sequences. They exercise
//! text-service commits and popup results without native windows or a display.

use crate::{
    AccessibilityBuilder, FontContext, PopupCommandQueue, PopupResult, PopupValue,
    popup_runtime::PopupCommand,
    text_input::{
        TextInput as Model, TextInputContextMenuAction, TextInputStyle, TextInputSuggestion,
        controller_without_clipboard,
    },
    theme::{Appearance, FONT_SIZE_TEXT_BOX},
    widgets::{
        Column, Event, Row, TableViewport, TableViewportColors, TextInputActionLabels, Widget,
        text_input::{
            TextInput, TextInputChrome, TextInputHandle, secret_visibility::SecretVisibilityToggle,
        },
    },
};
use accesskit::{Action, ActionRequest, Role, TreeId};
use skia_safe::{FontMgr, Rect, surfaces};
use winit::{
    event::{ElementState, Ime, KeyEvent},
    keyboard::{Key, KeyCode, KeyLocation, ModifiersState, PhysicalKey},
};

struct Chrome;

impl TextInputChrome for Chrome {
    fn label(&self) -> &str {
        ""
    }

    fn placeholder(&self) -> &str {
        ""
    }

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

#[test]
fn palette_commit_retains_target_selection_and_subsequent_typing_through_containers() {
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

#[test]
fn context_menu_handoff_preserves_selection_and_explicit_blur_still_ends_focus() {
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
        input.context_menu_source_id.clone(),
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
    input.suggestion_popup_visible = true;
    let action = input.suggestion_actions.insert("chosen".into());
    Widget::<()>::handle_event(&mut input, Event::WindowFocused(false));
    assert!(target.is_live());
    let commands = queue.drain();
    let closes_menu = commands.iter().any(|command| {
        matches!(command,
        PopupCommand::Close { source_id } if source_id.matches(&input.suggestion_menu_source_id))
    });

    assert!(
        !closes_menu,
        "native activation queued a close for the open suggestion menu"
    );

    assert!(input.suggestion_popup_visible);

    let result = PopupResult::new(
        input.suggestion_menu_source_id.clone(),
        PopupValue::Menu(action),
    );

    Widget::<()>::handle_event(&mut input, Event::PopupResult(&result));
    assert_eq!(model.text(), "chosen");
    assert!(target.is_live());
    assert!(!input.suggestion_popup_visible);
}

#[test]
fn explicit_suggestion_field_blur_closes_the_menu_and_ends_editing() {
    let queue = PopupCommandQueue::new();
    let model = TextInputHandle::new(Chrome, "typed".into(), false);
    let mut input =
        TextInput::with_controller(model, &queue.producer(), controller_without_clipboard());
    assert!(Widget::<()>::focus_first(&mut input));
    let target = Widget::<()>::editing(&input).unwrap().target;
    input.suggestion_popup_visible = true;
    Widget::<()>::handle_event(&mut input, Event::Focused(false));
    assert!(!input.suggestion_popup_visible);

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
    let mut toggle = SecretVisibilityToggle::new().unwrap();
    toggle.pointer_pressed = true;
    input.secret_visibility = Some(Box::new(toggle));

    Widget::<()>::handle_event(&mut input, Event::WindowFocused(false));
    assert!(!input.secret_visibility.as_ref().unwrap().pointer_pressed);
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
        fn label(&self) -> &str {
            "fixture.target"
        }

        fn placeholder(&self) -> &str {
            ""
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
            fill: skia_safe::Color::TRANSPARENT,
            border: skia_safe::Color::TRANSPARENT,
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

        root.handle_event(Event::KeyboardInput(&letter()));
        root.handle_event(Event::Ime(Ime::Commit("한".into())));
        assert_eq!(first.text(), "first");
        assert_eq!(second.text(), "secondx한");
    }
}
