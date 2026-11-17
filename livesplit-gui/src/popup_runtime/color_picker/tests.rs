//! Color-picker styling and local effects across nested text-menu dismissal.
//!
//! Style tests construct no controller or native service. The Windows publication
//! case uses the pinned clipboard constructor's empty wrapper, without opening or
//! querying a native clipboard/window. Other platforms omit that construction.
//! Caller-authored request colors remain snapshots; only the text-input defaults
//! identified by the helper may follow the supplied resolved appearance.
//! The Escape sequence uses real child/parent content without native windows;
//! hosts with a native clipboard constructor run it explicitly on a desktop.

use crate::{
    PopupCommandQueue,
    color_model::ColorValue,
    graphics::{Color, Point},
    input::{ElementState, Ime, Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey},
    popup_runtime::{
        PopupClose,
        color_picker::{
            ColorPickerPopup, editing::portable::TEXT_INPUT_CONTEXT_MENU_WIDTH,
            inputs::color_picker_text_input_style,
        },
        content::PopupContent,
        text_input_context_menu::{TextInputContextMenuPopup, TextInputContextMenuPopupRequest},
    },
    text_input::{EditCommand, TextInputContextMenuAction, TextInputContextMenuState},
    theme::{Appearance, FONT_SIZE_BODY},
    widgets::{ColorPickerLabels, ColorPickerPopupRequest, PopupMenuInitialSelection},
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
            color: ColorValue::new(0.2, 0.4, 0.6, 1.0),
            logical_width: f64::from(style.popup_width),
            style,
            labels: Rc::new(ColorPickerLabels::for_tests()),
            logical_position: Point::new(0.0, 0.0),
            screen_position: PhysicalPosition::new(0, 0),
        },
        queue.producer(),
    );

    (picker, queue)
}

fn key(named: NamedKey) -> KeyEvent {
    KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        logical_key: Key::Named(named),
        text: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        key_without_modifiers: Key::Named(named),
        text_with_all_modifiers: None,
    }
}

#[cfg_attr(
    not(target_os = "windows"),
    ignore = "requires a native clipboard service; run in a desktop session"
)]
#[test]
fn interpreted_edits_publish_valid_color_changes_and_cancel_preedit_first() {
    let (mut picker, queue) = picker();
    picker.handle_keyboard_input(&key(NamedKey::Tab));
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

// The pinned Windows clipboard constructor creates an inert wrapper. Other
// platforms need their native clipboard service even though these tests create
// no windows; run them explicitly in a desktop session on those hosts.
#[cfg_attr(
    not(target_os = "windows"),
    ignore = "requires a native clipboard service; run in a desktop session"
)]
#[test]
fn escape_release_after_a_nested_menu_closes_keeps_the_picker_open() {
    let (mut picker, queue) = picker();
    picker.handle_keyboard_input(&key(NamedKey::Tab));
    assert!(picker.ime_allowed());
    let color = picker.current_color();
    let mut escape = key(NamedKey::Escape);

    {
        let mut menu = TextInputContextMenuPopup::new(TextInputContextMenuPopupRequest {
            state: TextInputContextMenuState::default(),
            initial_selection: PopupMenuInitialSelection::FirstSelectable,
            logical_position: Point::new(0.0, 0.0),
            screen_position: PhysicalPosition::new(0, 0),
            logical_width: TEXT_INPUT_CONTEXT_MENU_WIDTH,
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

#[cfg_attr(
    not(target_os = "windows"),
    ignore = "requires a native clipboard service; run in a desktop session"
)]
#[test]
fn escape_closes_focused_color_fields_without_publishing_valid_or_invalid_drafts() {
    for invalid in [false, true] {
        let (mut picker, queue) = picker();
        picker.handle_keyboard_input(&key(NamedKey::Tab));
        assert!(picker.ime_allowed());

        if invalid {
            picker
                .inputs
                .apply_context_menu_action(TextInputContextMenuAction::SelectAll);
            picker.handle_ime(Ime::Commit("invalid".into()));
        }

        let color = picker.current_color();
        let update = picker.handle_keyboard_input(&key(NamedKey::Escape));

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

#[cfg_attr(
    not(target_os = "windows"),
    ignore = "requires a native clipboard service; run in a desktop session"
)]
#[test]
fn escape_cancels_color_field_preedit_before_dismissing_the_picker() {
    let (mut picker, queue) = picker();
    picker.handle_keyboard_input(&key(NamedKey::Tab));
    picker.handle_ime(Ime::Enabled);
    picker.handle_ime(Ime::Preedit("あ".into(), Some((0, "あ".len()))));
    let color = picker.current_color();
    let mut escape = key(NamedKey::Escape);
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

// Construction uses the Windows clipboard's empty wrapper; the test never opens
// a clipboard or window. Other hosts keep their pure field-model coverage.
#[cfg(target_os = "windows")]
#[test]
fn nested_text_menu_result_changes_the_picker_before_its_next_frame() -> crate::GuiResult<()> {
    use crate::{
        PopupCommandQueue, PopupResult,
        graphics::{surfaces, text::FontMgr},
        popup_runtime::color_picker::*,
    };
    use std::io;

    let queue = PopupCommandQueue::new();
    let style = Appearance::Dark.color_picker_style();
    let width = style.popup_width;
    let original = ColorValue::new(0.0, 0.0, 1.0, 1.0);

    let mut picker = ColorPickerPopup::new(
        ColorPickerPopupRequest {
            color: original,
            style,
            labels: Rc::new(ColorPickerLabels::for_tests()),
            logical_position: Point::new(0.0, 0.0),
            screen_position: PhysicalPosition::new(0, 0),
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
            appearance: Appearance::Dark,
            material: false,
        },
    )?;
    picker.handle_cursor_moved(point);

    picker.handle_mouse_input(
        ElementState::Pressed,
        MouseButton::Left,
        ClickSettings::SINGLE,
    );

    picker.handle_mouse_input(
        ElementState::Released,
        MouseButton::Left,
        ClickSettings::SINGLE,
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
        picker.inputs.edited_color(original),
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
#[cfg_attr(
    not(target_os = "windows"),
    ignore = "requires a native clipboard service; run in a desktop session"
)]
#[test]
fn the_menu_key_opens_a_focused_fields_menu_on_the_platforms_edge() {
    use crate::{
        WindowId,
        popup_runtime::commands::{PopupCommand, PopupOpen},
    };

    let (mut picker, queue) = picker();
    // Stands in for the popup's opened window, which anchors the menu.
    picker.window_id = Some(WindowId::from_raw(1));
    picker.handle_keyboard_input(&key(NamedKey::Tab));
    assert!(picker.ime_allowed(), "Tab focuses the first color field");
    queue.drain();

    let mut menu_key = key(NamedKey::ContextMenu);
    picker.handle_keyboard_input(&menu_key);
    menu_key.state = ElementState::Released;
    picker.handle_keyboard_input(&menu_key);

    let menus = queue
        .drain()
        .into_iter()
        .filter(|command| {
            matches!(
                command,
                PopupCommand::Open {
                    popup: PopupOpen::Prepared(_)
                }
            )
        })
        .count();
    assert_eq!(menus, 1, "one press and release opens exactly one menu");
}

// On Windows the pinned arboard constructor creates an empty wrapper. Linux and
// macOS require a native clipboard service, which this ordinary fixture must avoid.
#[cfg(target_os = "windows")]
#[test]
fn context_menu_publication_uses_the_picker_queue_and_preserves_selection_only_on_success() {
    use crate::popup_runtime::{
        color_picker::*,
        commands::{PopupCommand, PopupCommandQueue, PopupOpen},
    };

    let queue = PopupCommandQueue::new();
    let independent = PopupCommandQueue::new();

    let mut picker = ColorPickerPopup::new(
        ColorPickerPopupRequest {
            color: ColorValue::new(0.25, 0.5, 0.75, 1.0),
            style: Appearance::Dark.color_picker_style(),
            labels: Rc::new(ColorPickerLabels::for_tests()),
            logical_position: Point::new(2.0, 3.0),
            screen_position: PhysicalPosition::new(20, 30),
            logical_width: 160.0,
        },
        queue.producer(),
    );

    let source = picker.editing.context_menu.clone();
    let owner = WindowId::from_raw(49);

    let request = || TextInputContextMenuPopupRequest {
        initial_selection: PopupMenuInitialSelection::None,
        state: TextInputContextMenuState::default(),
        logical_position: Point::new(4.0, 5.0),
        screen_position: PhysicalPosition::new(40, 50),
        logical_width: TEXT_INPUT_CONTEXT_MENU_WIDTH,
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
) -> crate::popup_runtime::PopupUpdate {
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
#[cfg_attr(
    not(target_os = "windows"),
    ignore = "constructs a native clipboard controller"
)]
fn controls_are_named_by_the_callers_labels_and_set_colors() {
    use crate::{
        PopupValue,
        accesskit::{Action, ActionData, Role},
        color_model::{PREDEFINED_COLORS, format_hex, rgb_to_hsv},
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
    assert_eq!(role(&format_hex(PREDEFINED_COLORS[0])), Some(Role::Button));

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
    assert_eq!(picker.inputs.focused(), Some(2));

    // A swatch chooses its color.
    act(
        &mut picker,
        &format_hex(PREDEFINED_COLORS[1]),
        Action::Click,
        None,
    );
    assert_eq!(picker.current_color(), PREDEFINED_COLORS[1]);
}

#[test]
#[cfg_attr(
    not(target_os = "windows"),
    ignore = "constructs a native clipboard controller"
)]
fn accessibility_field_edits_preserve_the_draft_and_repaint_focus_changes() {
    use crate::{
        accesskit::{Action, ActionData},
        color_model::format_hex,
        text_input::KillBuffer,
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
    assert_eq!(picker.inputs.text(0), "127.5");
    assert_eq!(picker.current_color().r, 0.5);
    picker
        .inputs
        .handle_edit_command(EditCommand::SelectAll, &KillBuffer::default());
    picker.apply_text_input_state();
    assert_eq!(picker.current_color().r, 0.5);

    act(
        &mut picker,
        "fixture.red",
        Action::SetValue,
        Some(ActionData::Value("invalid".into())),
    );
    let swatch = crate::color_model::PREDEFINED_COLORS[0];
    picker.set_color(swatch);
    let update = act(&mut picker, &format_hex(swatch), Action::Click, None);
    assert!(update.redraw_popup);
    assert!(update.result.is_none());
    assert_eq!(picker.inputs.focused(), None);
}
