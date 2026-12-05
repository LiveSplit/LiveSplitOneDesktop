//! Color-picker styling and local effects across nested text-menu dismissal.
//!
//! Fixtures own their popup queues and edit fields. Opening a text menu probes
//! pasteable content, so menu-key tests use a controller without a clipboard.
//! Caller-authored request colors remain snapshots while the text-input
//! defaults follow the supplied appearance.

use crate::{
    PopupCommandQueue,
    appearance::theme::{Appearance, FONT_SIZE_BODY},
    graphics::{Color, Point, color::editing::ColorValue},
    host::window::anchor::PopupAnchor,
    interaction::events::{ElementState, Ime, KeyEvent, NamedKey},
    popup::{
        PopupClose,
        content::{
            PopupContent,
            color_picker::{
                ColorPickerPopup, fields::color_picker_text_input_style, navigation::Target,
            },
            text_input_context_menu::TextInputContextMenuPopup,
        },
        drawing::material::PopupSurface,
    },
    text::editor::{EditCommand, TextInputContextMenuAction, TextInputContextMenuState},
    widgets::{
        ColorPickerLabels, ColorPickerPopupRequest, PopupMenuInitialSelection,
        overlays::text_menu::TextInputContextMenuPopupRequest,
    },
};
use dpi::PhysicalPosition;
use std::rc::Rc;

#[track_caller]
fn picker() -> (ColorPickerPopup, PopupCommandQueue) {
    let queue = PopupCommandQueue::new();
    let style = Appearance::Dark.color_picker_style();

    // Exact byte channels keep focus-time formatting out of dismissal checks.
    let picker = ColorPickerPopup::new(
        ColorPickerPopupRequest {
            clipboard: Default::default(),
            color: ColorValue::new(0.2, 0.4, 0.6, 1.0),
            logical_width: f64::from(style.popup_width),
            style,
            labels: Rc::new(ColorPickerLabels::for_tests()),
        },
        queue.producer(),
    );

    (picker, queue)
}

#[test]
fn interpreted_edits_publish_valid_color_changes_and_cancel_preedit_first() {
    let (mut picker, queue) = picker();
    picker.focus(Some(Target::Field(0)), true);
    assert!(picker.ime_allowed());
    let editor = PopupContent::editing(&picker).unwrap();
    let original = picker.current_color();

    PopupContent::handle_edit_command(
        &mut picker,
        EditCommand::SelectAll,
        false,
        &Default::default(),
    );

    picker.handle_ime(Ime::Commit("00ff00".into()));
    let green = picker.current_color();
    assert_ne!(green, original);

    let update = PopupContent::handle_edit_command(
        &mut picker,
        EditCommand::Undo,
        false,
        &Default::default(),
    );

    assert_eq!(picker.current_color(), original);
    assert!(update.redraw_owner && update.result.is_some());
    PopupContent::handle_edit_command(&mut picker, EditCommand::Redo, false, &Default::default());
    assert_eq!(picker.current_color(), green);

    assert!(
        editor
            .target
            .matches(&PopupContent::editing(&picker).unwrap().target)
    );

    picker.handle_ime(Ime::Preedit("한".into(), Some((0, 3))));

    let update = PopupContent::handle_edit_command(
        &mut picker,
        EditCommand::Cancel,
        false,
        &Default::default(),
    );

    assert_eq!(update.close, PopupClose::None);
    assert!(picker.ime_allowed());
    assert_eq!(picker.current_color(), green);

    assert_eq!(
        PopupContent::handle_edit_command(
            &mut picker,
            EditCommand::Cancel,
            false,
            &Default::default()
        )
        .close,
        PopupClose::Subtree
    );

    assert!(queue.drain().is_empty());
    drop(picker);
    assert!(!editor.target.is_live());
}

#[test]
fn escape_release_after_a_nested_menu_closes_keeps_the_picker_open() {
    let (mut picker, queue) = picker();
    picker.focus(Some(Target::Field(0)), true);
    assert!(picker.ime_allowed());
    let color = picker.current_color();
    let mut escape = KeyEvent::press_for_tests(NamedKey::Escape);

    {
        let mut menu = TextInputContextMenuPopup::new(TextInputContextMenuPopupRequest {
            state: TextInputContextMenuState::default(),
            initial_selection: PopupMenuInitialSelection::FirstSelectable,
            position: Point::new(0.0, 0.0),
            screen_position: PhysicalPosition::new(0, 0),
            logical_width: TextInputContextMenuPopupRequest::WIDTH,
        });
        let update = menu.handle_keyboard_input(&escape);
        assert_eq!(update.close, PopupClose::Subtree);
        assert_eq!(update.result, None);
    }

    // Native focus/input forwarding can return to the picker between the press
    // and release. The same physical key must close only the active menu level.
    escape.state = ElementState::Released;
    let update = picker.handle_keyboard_input(&escape);
    assert_eq!(update.close, PopupClose::None);
    assert_eq!(update.result, None);
    assert!(!update.redraw_owner && !update.redraw_popup);
    assert_eq!(picker.current_color(), color);
    assert!(queue.drain().is_empty());

    escape.state = ElementState::Pressed;
    let update = picker.handle_keyboard_input(&escape);
    assert_eq!(update.close, PopupClose::Subtree);
    assert_eq!(update.result, None);
    assert!(queue.drain().is_empty());
}

#[test]
fn escape_closes_focused_color_fields_without_publishing_valid_or_invalid_drafts() {
    for invalid in [false, true] {
        let (mut picker, queue) = picker();
        picker.focus(Some(Target::Field(0)), true);
        assert!(picker.ime_allowed());

        if invalid {
            picker
                .inputs
                .borrow_mut()
                .apply_context_menu_action(TextInputContextMenuAction::SelectAll);
            picker.handle_ime(Ime::Commit("invalid".into()));
        }

        let color = picker.current_color();
        let update = picker.handle_keyboard_input(&KeyEvent::press_for_tests(NamedKey::Escape));

        assert_eq!(
            update.close,
            PopupClose::Subtree,
            "invalid draft: {invalid}"
        );

        assert_eq!(update.result, None);
        assert!(!update.redraw_owner && !update.redraw_popup);
        assert_eq!(picker.current_color(), color);
        assert!(queue.drain().is_empty());
    }
}

#[test]
fn escape_cancels_color_field_preedit_before_dismissing_the_picker() {
    let (mut picker, queue) = picker();
    picker.focus(Some(Target::Field(0)), true);
    picker.handle_ime(Ime::Enabled);
    picker.handle_ime(Ime::Preedit("あ".into(), Some((0, "あ".len()))));
    let color = picker.current_color();
    let mut escape = KeyEvent::press_for_tests(NamedKey::Escape);
    let update = picker.handle_keyboard_input(&escape);
    assert_eq!(update.close, PopupClose::None);
    assert_eq!(update.result, None);
    assert!(picker.ime_allowed(), "cancelling preedit keeps field focus");

    escape.state = ElementState::Released;

    assert_eq!(
        picker.handle_keyboard_input(&escape).close,
        PopupClose::None
    );

    escape.state = ElementState::Pressed;

    assert_eq!(
        picker.handle_keyboard_input(&escape).close,
        PopupClose::Subtree
    );

    assert_eq!(picker.current_color(), color);
    assert!(queue.drain().is_empty());
}

#[test]
fn nested_text_menu_result_changes_the_picker_before_its_next_frame() -> crate::GuiResult<()> {
    use crate::{
        PopupCommandQueue, PopupResult,
        graphics::{surfaces, text::FontMgr},
        popup::content::color_picker::*,
    };
    use std::io;

    let queue = PopupCommandQueue::new();
    let style = Appearance::Dark.color_picker_style();
    let width = style.popup_width;
    let original = ColorValue::new(0.0, 0.0, 1.0, 1.0);

    let mut picker = ColorPickerPopup::new(
        ColorPickerPopupRequest {
            clipboard: Default::default(),
            color: original,
            style,
            labels: Rc::new(ColorPickerLabels::for_tests()),
            logical_width: f64::from(width),
        },
        queue.producer(),
    );

    let height = picker.popup_height() as f32;
    let point = picker.geometry().input_rect(0, width, height).center();
    let mut surface = surfaces::raster_n32_premul((width.ceil() as i32, height.ceil() as i32))
        .ok_or_else(|| io::Error::other("picker result fixture allocation failed"))?;
    picker.render(
        surface.canvas(),
        &FontContext::new(FontMgr::new()),
        width,
        height,
        true,
        PopupSurface {
            chrome: crate::platform::window::popup::POPUP_CHROME,
            appearance: Appearance::Dark,
            material: false,
        },
    )?;
    picker.move_pointer(point, None);

    picker.handle_mouse_input(
        ElementState::Pressed,
        MouseButton::Left,
        None,
        ClickSettings::SINGLE,
        None,
    );

    picker.handle_mouse_input(
        ElementState::Released,
        MouseButton::Left,
        None,
        ClickSettings::SINGLE,
        None,
    );

    for action in [
        TextInputContextMenuAction::SelectAll,
        TextInputContextMenuAction::Delete,
    ] {
        let result = PopupResult::new(
            picker.editing.context_menu.clone(),
            PopupValue::TextInput(action),
        );

        assert!(picker.handle_result(&result).redraw_popup);
    }

    assert!(matches!(
        picker
            .inputs
            .borrow_mut()
            .edited_color(PickedColor::new(original)),
        ColorInputEdit::Invalid
    ));

    assert_eq!(
        picker.current_color(),
        original,
        "invalid text keeps the current color"
    );

    let update = picker.handle_ime(Ime::Commit("#FF0000".into()));

    assert_eq!(
        update.result,
        Some(PopupValue::Color(ColorValue::new(1.0, 0.0, 0.0, 1.0)))
    );

    Ok(())
}

#[test]
fn input_styles_preserve_request_colors_and_use_only_explicit_live_defaults() {
    let mut captured = Appearance::Dark.color_picker_style();
    // Tagged request colors distinguish retained caller styling from rebuilding
    // the complete input or picker style out of the live appearance.
    const CAPTURED_FILL: Color = Color::from_rgb(17, 31, 47);
    const CAPTURED_TEXT: Color = Color::from_rgb(53, 71, 89);
    const CAPTURED_INVALID: Color = Color::from_rgb(97, 113, 131);
    captured.colors.input_fill = CAPTURED_FILL;
    captured.colors.input_text = CAPTURED_TEXT;
    captured.colors.invalid_input_text = CAPTURED_INVALID;

    for appearance in [Appearance::Dark, Appearance::Light, Appearance::Dark] {
        let live = appearance.text_input_style(FONT_SIZE_BODY);

        for invalid in [false, true] {
            let input = color_picker_text_input_style(&captured, invalid, appearance);
            assert_eq!(input.invalid, invalid);
            assert_eq!(input.colors.fill, CAPTURED_FILL);
            assert_eq!(input.colors.text, CAPTURED_TEXT);
            assert_eq!(input.colors.invalid_text, CAPTURED_INVALID);
            assert_eq!(input.colors.invalid_border, CAPTURED_INVALID);

            assert_eq!(
                input.colors.focused_border,
                captured.colors.input_focus_border
            );

            assert_eq!(input.colors.label, captured.colors.muted_text);
            assert_eq!(input.colors.selection, live.colors.selection);

            assert_eq!(
                input.colors.unfocused_selection,
                live.colors.unfocused_selection
            );

            assert_eq!(
                input.colors.preedit_background,
                live.colors.preedit_background
            );
        }
    }
}

// The Menu key acts on its release on Windows (as DefWindowProc does) and on its
// press elsewhere; the picker ignores other releases (see the Escape case
// above), which must not swallow the Windows menu request.
#[test]
fn the_menu_key_opens_once_at_the_embedded_fields_caret() {
    use crate::{
        FontContext, WindowId,
        graphics::{surfaces, text::FontMgr},
        popup::{
            commands::{PopupCommand, PopupOpen},
            content::color_picker::fields::{ColorPickerInputs, model::ColorPickerMode},
            drawing::material::PopupSurface,
        },
    };

    let (mut picker, queue) = picker();
    *picker.inputs.borrow_mut() =
        ColorPickerInputs::without_clipboard(ColorPickerMode::Hex, picker.current_color());
    // Stands in for the popup's opened window, which anchors the menu.
    picker.window_id = Some(WindowId::from_raw(1));
    // A picker embedded in another editor can lay out well away from (0, 0).
    picker.origin = Point::new(65.0, 140.0);
    picker.focus(Some(Target::Field(0)), true);
    assert!(picker.ime_allowed(), "the first color field accepts text");
    let width = picker.request.logical_width as f32;
    let height = picker.popup_height() as f32;
    let mut surface = surfaces::raster_n32_premul((
        (picker.origin.x + width).ceil() as i32,
        (picker.origin.y + height).ceil() as i32,
    ))
    .unwrap();
    picker
        .render(
            surface.canvas(),
            &FontContext::new(FontMgr::new()),
            width,
            height,
            false,
            PopupSurface {
                chrome: crate::platform::window::popup::POPUP_CHROME,
                appearance: Appearance::Dark,
                material: false,
            },
        )
        .unwrap();
    let caret = picker.ime_cursor_area().unwrap();
    let expected = Point::new(caret.position.x, caret.position.y + caret.size.1);
    assert_ne!(
        expected.x,
        picker.geometry().input_rect(0, width, height).center_x()
    );
    queue.drain();

    let mut menu_key = KeyEvent::press_for_tests(NamedKey::ContextMenu);
    picker.handle_keyboard_input(&menu_key);
    menu_key.state = ElementState::Released;
    picker.handle_keyboard_input(&menu_key);

    let Ok(
        [
            PopupCommand::Open {
                popup: PopupOpen::Prepared(menu),
            },
        ],
    ) = <[_; 1]>::try_from(queue.drain())
    else {
        panic!("one press and release opens exactly one menu");
    };
    assert_eq!(
        menu.spec(Default::default(), None).anchor,
        PopupAnchor::Point(expected)
    );
}

#[test]
fn context_menu_publication_uses_the_picker_queue_and_preserves_selection_only_on_success() {
    use crate::popup::{
        commands::{PopupCommand, PopupCommandQueue, PopupOpen},
        content::color_picker::*,
    };

    let queue = PopupCommandQueue::new();
    let independent = PopupCommandQueue::new();

    let mut picker = ColorPickerPopup::new(
        ColorPickerPopupRequest {
            clipboard: Default::default(),
            color: ColorValue::new(0.25, 0.5, 0.75, 1.0),
            style: Appearance::Dark.color_picker_style(),
            labels: Rc::new(ColorPickerLabels::for_tests()),
            logical_width: 160.0,
        },
        queue.producer(),
    );

    let source = picker.editing.context_menu.clone();
    let owner = WindowId::from_raw(49);

    let request = || TextInputContextMenuPopupRequest {
        initial_selection: PopupMenuInitialSelection::None,
        state: TextInputContextMenuState::default(),
        position: Point::new(4.0, 5.0),
        screen_position: PhysicalPosition::new(40, 50),
        logical_width: TextInputContextMenuPopupRequest::WIDTH,
    };

    let update = picker.publish_context_menu(owner, request());
    assert!(update.redraw_popup);
    assert!(
        !update.redraw_owner && !update.should_close() && update.close != PopupClose::Hierarchy
    );
    assert!(picker.preserve_selection_on_next_blur);
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open {
        popup: PopupOpen::Prepared(menu)
    }] if menu.source_matches(&source) && menu.owner_window_id() == owner));
    assert!(independent.drain().is_empty());
    picker.preserve_selection_on_next_blur = false;
    drop(queue);
    let update = picker.publish_context_menu(owner, request());

    assert!(
        !update.redraw_popup
            && !update.redraw_owner
            && !update.should_close()
            && update.close != PopupClose::Hierarchy
    );

    assert!(!picker.preserve_selection_on_next_blur);
    assert!(independent.drain().is_empty());
}

/// A tree's nodes and the paths they were published with.
type PickerTree = (
    Vec<(crate::accesskit::NodeId, crate::accesskit::Node)>,
    std::collections::HashMap<crate::accesskit::NodeId, Vec<usize>>,
);

/// The picker's tree and its nodes' paths.
#[track_caller]
fn picker_tree(picker: &ColorPickerPopup) -> PickerTree {
    let mut builder =
        crate::AccessibilityBuilder::new("", crate::graphics::Rect::from_wh(200.0, 400.0));
    let children = picker.accessibility_nodes(&mut builder);
    let (update, paths) = builder.finish(children).into_parts();
    (update.nodes, paths)
}

/// Perform `action` with `data` on the node labeled `label`.
#[track_caller]
fn act(
    picker: &mut ColorPickerPopup,
    label: &str,
    action: crate::accesskit::Action,
    data: Option<crate::accesskit::ActionData>,
) -> crate::popup::PopupUpdate {
    let (nodes, paths) = picker_tree(picker);
    let (id, _) = nodes
        .iter()
        .find(|(_, node)| node.label() == Some(label))
        .unwrap_or_else(|| panic!("no control is labeled {label:?}"));
    picker.handle_accessibility_request(
        &paths[id],
        &crate::accesskit::ActionRequest {
            action,
            target_tree: crate::accesskit::TreeId::ROOT,
            target_node: *id,
            data,
        },
    )
}

#[test]
fn controls_are_named_by_the_callers_labels_and_set_colors() {
    use crate::{
        PopupValue,
        accesskit::{Action, ActionData, Role},
        graphics::color::editing::{PREDEFINED_COLORS, rgb_to_hsv},
    };

    let (mut picker, _queue) = picker();
    let (nodes, _) = picker_tree(&picker);
    let role = |label: &str| {
        nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .map(|(_, node)| node.role())
    };
    assert_eq!(role("fixture.hue"), Some(Role::Slider));
    assert_eq!(role("fixture.opacity"), Some(Role::Slider));
    assert_eq!(role("fixture.format"), Some(Role::Button));
    // The picker opens with the hex field and opacity.
    assert_eq!(role("fixture.hex"), Some(Role::TextInput));
    assert_eq!(role("fixture.preset.Red"), Some(Role::Button));

    // A slider step moves the hue by a degree and publishes the color.
    let (hue, _, _) = rgb_to_hsv(picker.current_color());
    let update = act(&mut picker, "fixture.hue", Action::Increment, None);
    assert!(matches!(update.result, Some(PopupValue::Color(_))));
    let (next, _, _) = rgb_to_hsv(picker.current_color());
    assert!((next - (hue.round() + 1.0)).abs() < 0.6, "{hue} -> {next}");

    let update = act(
        &mut picker,
        "fixture.opacity",
        Action::SetValue,
        Some(ActionData::NumericValue(50.0)),
    );
    assert!(update.redraw_owner);
    assert!((picker.current_color().a - 0.5).abs() < f32::EPSILON);

    // The format button switches to RGB, whose fields are named in words.
    act(&mut picker, "fixture.format", Action::Click, None);
    let update = act(
        &mut picker,
        "fixture.red",
        Action::SetValue,
        Some(ActionData::Value("255".into())),
    );
    assert!(matches!(update.result, Some(PopupValue::Color(_))));
    assert!((picker.current_color().r - 1.0).abs() < f32::EPSILON);

    // Invalid drafts stay editable without publishing another color.
    let update = act(
        &mut picker,
        "fixture.green",
        Action::SetValue,
        Some(ActionData::Value("fixture.invalid".into())),
    );
    assert!(update.result.is_none());

    // Focusing a field makes it the focus.
    assert!(act(&mut picker, "fixture.blue", Action::Focus, None).redraw_popup);
    assert_eq!(picker.inputs.borrow().focused(), Some(2));

    // A swatch chooses its color.
    act(&mut picker, "fixture.preset.Pink", Action::Click, None);
    assert_eq!(picker.current_color(), PREDEFINED_COLORS[1]);
}

#[test]
fn invalid_color_channels_explain_their_accepted_values_and_clear_on_correction() {
    use crate::accesskit::{Action, ActionData, Invalid, Live, Role};

    let (mut picker, _queue) = picker();
    for (field, hint, bad, good) in [
        ("fixture.hex", "fixture.invalid_hex", "#ABCD", "#F80"),
        ("fixture.red", "fixture.invalid_rgb", "256", "127.5"),
        ("fixture.hue", "fixture.invalid_hue", "361", "360"),
        (
            "fixture.saturation",
            "fixture.invalid_percentage",
            "-1",
            "100",
        ),
    ] {
        if matches!(field, "fixture.red" | "fixture.hue") {
            act(&mut picker, "fixture.format", Action::Click, None);
        }
        // A slider and text field can have the same name. Route to the edit.
        let (nodes, paths) = picker_tree(&picker);
        let id = nodes
            .iter()
            .find(|(_, n)| n.role() == Role::TextInput && n.label() == Some(field))
            .unwrap()
            .0;
        let original = picker.current_color();
        let mut error_id = None;
        for (text, invalid) in [(bad, true), ("?", true), (good, false)] {
            picker.handle_accessibility_request(
                &paths[&id],
                &crate::accesskit::ActionRequest {
                    action: Action::SetValue,
                    target_tree: crate::accesskit::TreeId::ROOT,
                    target_node: id,
                    data: Some(ActionData::Value(text.into())),
                },
            );
            let (nodes, _) = picker_tree(&picker);
            let node = &nodes.iter().find(|(key, _)| *key == id).unwrap().1;
            assert_eq!(node.invalid(), invalid.then_some(Invalid::True));
            assert_eq!(node.description(), invalid.then_some(hint));
            if invalid {
                assert_eq!(picker.current_color(), original);
                let error = node.error_message().unwrap();
                if let Some(old) = error_id.replace(error) {
                    assert_eq!(old, error);
                }
                let status = &nodes.iter().find(|(key, _)| *key == error).unwrap().1;
                assert_eq!(status.label(), Some(hint));
                assert_eq!(status.live(), Some(Live::Polite));
            } else {
                assert_eq!(node.error_message(), None);
                assert!(nodes.iter().all(|(key, _)| Some(*key) != error_id));
            }
        }
    }
}

#[test]
fn accessibility_field_edits_preserve_the_draft_and_repaint_focus_changes() {
    use crate::{
        accesskit::{Action, ActionData},
        text::editor::KillBuffer,
    };
    let (mut picker, _queue) = picker();
    act(&mut picker, "fixture.format", Action::Click, None);
    act(&mut picker, "fixture.red", Action::Focus, None);
    act(
        &mut picker,
        "fixture.red",
        Action::SetValue,
        Some(ActionData::Value("127.5".into())),
    );
    assert_eq!(picker.inputs.borrow().text(0), "127.5");
    assert_eq!(picker.current_color().r, 0.5);
    picker
        .inputs
        .borrow_mut()
        .handle_edit_command(EditCommand::SelectAll, &KillBuffer::default());
    picker.apply_text_input_state();
    assert_eq!(picker.current_color().r, 0.5);

    act(
        &mut picker,
        "fixture.red",
        Action::SetValue,
        Some(ActionData::Value("invalid".into())),
    );
    let swatch = crate::graphics::color::editing::PREDEFINED_COLORS[0];
    picker.draft = picker.draft.with_color(swatch);
    let update = act(&mut picker, "fixture.preset.Red", Action::Click, None);
    assert!(update.redraw_popup);
    assert!(update.result.is_none());
    assert_eq!(picker.inputs.borrow().focused(), None);
}

#[cfg(win32_backend)]
#[test]
fn tsf_color_edit_reaches_the_popup_and_cannot_follow_focus_into_alpha() {
    use crate::{
        text::editor::native::{Edit, EditTarget},
        tsf::test_support::{Document, IS_DEFAULT, IS_NUMBER},
    };
    let (mut picker, _queue) = picker();
    picker.focus(Some(Target::Field(0)), true);
    let context = PopupContent::editing(&picker).unwrap();
    let document = Document::attach(&context).unwrap();
    assert_eq!(document.read(|e| e.input_scope()).unwrap(), IS_DEFAULT);
    let length = picker.inputs.borrow().text(0).encode_utf16().count() as i32;
    document
        .write(move |e| e.replace(0..length, "00ff00"))
        .unwrap();
    assert_eq!(picker.inputs.borrow().text(0), "00ff00");
    let notification = Edit {
        target: EditTarget::Retained(context.target),
        value: None,
        command: None,
        composing: false,
        composition_changed: false,
    };
    let update = PopupContent::native_text(&mut picker, &notification);
    assert!(update.result.is_some());
    assert_eq!(picker.inputs.borrow().text(0), "00ff00");
    picker.focus(Some(Target::Field(1)), true);
    assert!(document.write(|e| e.replace(0..1, "X")).is_err());
    let alpha = Document::attach(&PopupContent::editing(&picker).unwrap()).unwrap();
    assert_eq!(alpha.read(|e| e.input_scope()).unwrap(), IS_NUMBER);
}
