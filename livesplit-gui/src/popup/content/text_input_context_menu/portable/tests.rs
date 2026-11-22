//! CPU-painted text-input menus with explicit live label inputs.
//!
//! Requests contain no native owner, window or clipboard. Tests exercise the real
//! paint/action paths; label changes must preserve row geometry and enabled state.

use crate::{
    PopupValue,
    graphics::{AlphaType, ColorType, ImageInfo, surfaces, text::FontMgr},
    popup::{PopupClose, content::text_input_context_menu::portable::*},
    text::editor::{
        TextInputContextMenuAction as Action, TextInputContextMenuLabelsHandle,
        TextInputContextMenuState, test_context_menu_labels,
    },
    widgets::PopupMenuInitialSelection,
};
use dpi::PhysicalPosition;
use std::io;

// Match the request's standard logical width; height comes from production rows.
const MENU_WIDTH: i32 = 188;

#[test]
fn keyboard_menu_navigation_skips_disabled_actions_and_commits_only_with_enter() {
    use crate::interaction::events::{Key, KeyEvent, KeyLocation, NamedKey, PhysicalKey};

    let key = |named| KeyEvent {
        physical_key: PhysicalKey::Unidentified,
        logical_key: Key::Named(named),
        key_without_modifiers: Key::Named(named),
        text: None,
        text_with_all_modifiers: None,
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
    };

    for keyboard_open in [false, true] {
        let mut menu = popup();
        menu.request.state.can_cut = false;
        menu.request.state.can_copy = false;
        menu.request.initial_selection = if keyboard_open {
            PopupMenuInitialSelection::FirstSelectable
        } else {
            PopupMenuInitialSelection::None
        };

        let mut menu = TextInputContextMenuPopup::new(menu.request);
        assert_eq!(menu.hovered_index, keyboard_open.then_some(2));

        for (named, target) in [
            (NamedKey::Home, 2),
            (NamedKey::ArrowDown, 3),
            (NamedKey::End, 4),
            (NamedKey::ArrowDown, 2),
            (NamedKey::ArrowUp, 4),
        ] {
            let update = menu.handle_keyboard_input(&key(named));
            assert!(!update.should_close());
            assert_eq!(menu.hovered_index, Some(target));
            assert_eq!(update.result, None);
        }

        assert_eq!(
            menu.handle_keyboard_input(&key(NamedKey::Escape)).close,
            PopupClose::Subtree
        );

        let update = menu.handle_keyboard_input(&key(NamedKey::Enter));
        assert_eq!(update.close, PopupClose::Subtree);
        assert!(update.redraw_owner);

        assert_eq!(
            update.result,
            Some(PopupValue::TextInput(Action::SelectAll))
        );
    }
}

fn popup() -> TextInputContextMenuPopup {
    TextInputContextMenuPopup::new(TextInputContextMenuPopupRequest {
        initial_selection: PopupMenuInitialSelection::None,
        state: TextInputContextMenuState {
            can_cut: true,
            can_copy: true,
            can_paste: true,
            can_delete: true,
            can_select_all: true,
        },
        position: Point::new(0.0, 0.0),
        screen_position: PhysicalPosition::new(0, 0),
        logical_width: f64::from(MENU_WIDTH),
    })
}

fn pixels(
    popup: &mut TextInputContextMenuPopup,
    fonts: &FontContext,
    labels: &TextInputContextMenuLabelsHandle,
) -> GuiResult<Vec<u8>> {
    let height = popup.popup_height() as i32;
    let mut surface = surfaces::raster_n32_premul((MENU_WIDTH, height))
        .ok_or_else(|| io::Error::other("menu fixture surface allocation failed"))?;
    let snapshot = labels.snapshot();
    popup.render(
        surface.canvas(),
        fonts,
        MENU_WIDTH as f32,
        height as f32,
        &snapshot,
        PopupSurface {
            chrome: crate::platform::window::popup::POPUP_CHROME,
            appearance: theme::Appearance::Dark,
            material: false,
        },
    )?;

    let info = ImageInfo::new((MENU_WIDTH, height), ColorType::RGBA8888, AlphaType::Premul);

    let row_bytes = MENU_WIDTH as usize * 4;
    let mut pixels = vec![0; row_bytes * height as usize];

    if !surface
        .canvas()
        .read_pixels(&info, &mut pixels, row_bytes, (0, 0))
    {
        return Err(io::Error::other("menu fixture readback failed").into());
    }

    Ok(pixels)
}

#[test]
fn existing_and_new_menus_paint_current_labels_and_restore_without_geometry_changes()
-> GuiResult<()> {
    let labels = test_context_menu_labels();
    let original = labels.snapshot();
    let fonts = FontContext::new(FontMgr::new());
    let mut existing = popup();
    let original_height = existing.popup_height();
    let original_rows: Vec<_> = existing
        .items()
        .iter()
        .enumerate()
        .map(|(index, _)| existing.item_rect(index, MENU_WIDTH as f32))
        .collect();
    let before = pixels(&mut existing, &fonts, &labels)?;

    labels.set(TextInputContextMenuLabels {
        cut: "1".into(),
        copy: "2".into(),
        paste: "3".into(),
        delete: "4".into(),
        select_all: "5".into(),
    });
    let preview = pixels(&mut existing, &fonts, &labels)?;
    assert_ne!(before, preview);
    assert_eq!(preview, pixels(&mut popup(), &fonts, &labels)?);
    assert_eq!(existing.popup_height(), original_height);

    for (index, row) in original_rows.into_iter().enumerate() {
        assert_eq!(existing.item_rect(index, MENU_WIDTH as f32), row);
    }

    labels.set((*original).clone());
    assert_eq!(before, pixels(&mut existing, &fonts, &labels)?);
    Ok(())
}

#[test]
fn fixed_rows_preserve_action_order_and_disabled_click_behavior() {
    let mut popup = popup();
    popup.request.state.can_cut = false;
    popup.request.state.can_delete = false;

    for (index, (action, enabled)) in [
        (Action::Cut, false),
        (Action::Copy, true),
        (Action::Paste, true),
        (Action::Delete, false),
        (Action::SelectAll, true),
    ]
    .into_iter()
    .enumerate()
    {
        let row = popup.item_rect(index, MENU_WIDTH as f32);
        let center = Point::new(row.center_x(), row.center_y());
        assert_eq!(popup.hit_test(center), Some(index));
        popup.handle_cursor_moved(center);
        let press = popup.handle_mouse_input(ElementState::Pressed, MouseButton::Left);
        assert!(press.result.is_none() && !press.should_close());
        let update = popup.handle_mouse_input(ElementState::Released, MouseButton::Left);

        assert_eq!(
            update.result,
            enabled.then_some(PopupValue::TextInput(action))
        );
    }

    assert_eq!(popup.hit_test(Point::new(-1.0, -1.0)), None);
}

#[test]
fn context_menu_accepts_either_button_on_release_and_ignores_the_opening_release() {
    for button in [MouseButton::Left, MouseButton::Right] {
        let mut menu = popup();
        let copy = menu.item_rect(1, MENU_WIDTH as f32).center();
        menu.handle_cursor_moved(copy);
        let opening_release = menu.handle_mouse_input(ElementState::Released, button);
        assert!(opening_release.result.is_none() && !opening_release.should_close());

        let press = menu.handle_mouse_input(ElementState::Pressed, button);
        assert!(press.result.is_none() && !press.should_close());

        let release = menu.handle_mouse_input(ElementState::Released, button);
        assert_eq!(release.result, Some(PopupValue::TextInput(Action::Copy)));
        assert!(release.should_close());
    }
}

#[test]
fn editing_actions_are_named_menu_items_chosen_like_rows() {
    use crate::{
        AccessibilityBuilder,
        accesskit::{Action as AccessAction, ActionRequest, Role, TreeId},
        popup::{PopupAccessibilityInputs, content::PopupContent},
    };

    let labels = test_context_menu_labels();
    let mut menu = popup();
    menu.request.state.can_cut = false;
    let mut builder = AccessibilityBuilder::new("", Rect::from_wh(MENU_WIDTH as f32, 200.0));
    let children = menu.accessibility(
        &mut builder,
        PopupAccessibilityInputs {
            text_input_menu_labels: &labels,
        },
    );
    let (update, paths) = builder.finish(children).into_parts();
    let item = |label: &str| {
        update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .unwrap_or_else(|| panic!("no item {label:?}"))
    };

    assert_eq!(item("fixture.copy").1.role(), Role::MenuItem);
    assert!(item("fixture.cut").1.is_disabled());

    let (copy, _) = item("fixture.copy");
    let request = |action| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: *copy,
        data: None,
    };
    let path = paths[copy].clone();

    assert!(
        menu.handle_accessibility_action(&path, &request(AccessAction::Focus))
            .redraw_popup
    );
    let update = menu.handle_accessibility_action(&path, &request(AccessAction::Click));
    assert!(update.should_close());
    assert_eq!(update.result, Some(PopupValue::TextInput(Action::Copy)));

    // A disabled action does nothing.
    let (cut, _) = item("fixture.cut");
    let update = menu.handle_accessibility_action(
        &paths[cut].clone(),
        &ActionRequest {
            action: AccessAction::Click,
            target_tree: TreeId::ROOT,
            target_node: *cut,
            data: None,
        },
    );
    assert!(update.result.is_none());
}
