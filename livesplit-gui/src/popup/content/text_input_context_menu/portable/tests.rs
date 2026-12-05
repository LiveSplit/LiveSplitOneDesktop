//! CPU-painted text-input menus with explicit live label inputs.
//!
//! Requests contain no native owner, window or clipboard. Tests exercise the real
//! paint/action paths; label changes must preserve row geometry and enabled state.

use crate::{
    PopupValue,
    graphics::{AlphaType, ColorType, ImageInfo, icons, surfaces, text::FontMgr},
    interaction::events::MouseButton,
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
const MENU_WIDTH: i32 = TextInputContextMenuPopupRequest::WIDTH as i32;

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
        menu.request.state.can_redo = false;
        menu.request.initial_selection = if keyboard_open {
            PopupMenuInitialSelection::FirstSelectable
        } else {
            PopupMenuInitialSelection::None
        };

        let mut menu = TextInputContextMenuPopup::new(menu.request);
        let selected = |menu: &TextInputContextMenuPopup| {
            let row = menu.rows.get(menu.hovered_index?)?;
            row.item.as_ref().map(|(action, _)| *action)
        };
        assert_eq!(selected(&menu), keyboard_open.then_some(Action::Undo));

        for (named, target) in [
            (NamedKey::Home, Action::Undo),
            (NamedKey::ArrowDown, Action::Paste),
            (NamedKey::End, Action::SelectAll),
            (NamedKey::ArrowDown, Action::Undo),
            (NamedKey::ArrowUp, Action::SelectAll),
        ] {
            let update = menu.handle_keyboard_input(&key(named));
            assert!(!update.should_close());
            assert_eq!(selected(&menu), Some(target));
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

#[track_caller]
fn popup() -> TextInputContextMenuPopup {
    TextInputContextMenuPopup::new(TextInputContextMenuPopupRequest {
        initial_selection: PopupMenuInitialSelection::None,
        state: TextInputContextMenuState {
            can_undo: true,
            can_redo: true,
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

#[track_caller]
fn action_rect(menu: &TextInputContextMenuPopup, action: Action) -> Rect {
    menu.rows
        .iter()
        .find(|row| {
            row.item
                .as_ref()
                .is_some_and(|(candidate, _)| *candidate == action)
        })
        .expect("every standard edit action has a row")
        .rect(menu.logical_size().width as f32)
}

fn menu_surface(appearance: theme::Appearance) -> PopupSurface {
    PopupSurface {
        chrome: crate::platform::window::popup::POPUP_CHROME,
        appearance,
        material: false,
    }
}

fn pixels(
    popup: &mut TextInputContextMenuPopup,
    fonts: &FontContext,
    labels: &TextInputContextMenuLabelsHandle,
    appearance: theme::Appearance,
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
        menu_surface(appearance),
    )?;

    rgba(surface.canvas(), height)
}

fn rgba(canvas: &Canvas, height: i32) -> GuiResult<Vec<u8>> {
    let info = ImageInfo::new((MENU_WIDTH, height), ColorType::RGBA8888, AlphaType::Premul);

    let row_bytes = MENU_WIDTH as usize * 4;
    let mut pixels = vec![0; row_bytes * height as usize];

    if !canvas.read_pixels(&info, &mut pixels, row_bytes, (0, 0)) {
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
        .rows
        .iter()
        .map(|row| row.rect(MENU_WIDTH as f32))
        .collect();
    let appearance = theme::Appearance::Dark;
    let before = pixels(&mut existing, &fonts, &labels, appearance)?;

    labels.set(TextInputContextMenuLabels {
        undo: "u".into(),
        redo: "r".into(),
        cut: "1".into(),
        copy: "2".into(),
        paste: "3".into(),
        delete: "4".into(),
        select_all: "5".into(),
    });
    let preview = pixels(&mut existing, &fonts, &labels, appearance)?;
    assert_ne!(before, preview);
    assert_eq!(preview, pixels(&mut popup(), &fonts, &labels, appearance)?);
    assert_eq!(existing.popup_height(), original_height);

    for (index, row) in original_rows.into_iter().enumerate() {
        assert_eq!(existing.rows[index].rect(MENU_WIDTH as f32), row);
    }

    labels.set((*original).clone());
    assert_eq!(before, pixels(&mut existing, &fonts, &labels, appearance)?);
    Ok(())
}

#[test]
fn edit_rows_paint_their_glyphs_in_the_label_color() -> GuiResult<()> {
    let fonts = FontContext::new(FontMgr::new());
    let labels = test_context_menu_labels();
    let mut menu = popup();
    menu.request.state.can_delete = false;
    let paste = action_rect(&menu, Action::Paste);
    menu.handle_cursor_moved(paste.center());
    let height = menu.popup_height() as i32;

    // Include a palette whose highlighted text differs from ordinary text.
    for appearance in [
        theme::Appearance::Light,
        theme::Appearance::Dark,
        theme::Appearance::Dark.with_contrast(theme::Contrast::Increased),
    ] {
        let actual = pixels(&mut menu, &fonts, &labels, appearance)?;
        let mut reference = surfaces::raster_n32_premul((MENU_WIDTH, height))
            .ok_or_else(|| io::Error::other("menu icon reference allocation failed"))?;
        let canvas = reference.canvas();
        // An antialiased panel clip affects Skia's rounding even at interior
        // glyph edges. Compare the artwork over the same panel and clip.
        let (_panel, backdrop) = draw_menu_panel(
            canvas,
            Rect::from_wh(MENU_WIDTH as f32, height as f32),
            menu_surface(appearance),
        );
        let hover_ink =
            draw_menu_highlight(canvas, paste, appearance, backdrop, RowHighlight::Hover);

        // Paint just the icon column. This checks glyph identity, alignment,
        // and translucent disabled ink without depending on font rasterization.
        let ink = appearance.text_color();
        let actions = menu.rows.iter().filter(|row| row.item.is_some());
        for (row, (definition, color)) in actions.zip([
            (&icons::ROTATE_CCW_ICON, ink),
            (&icons::ROTATE_CW_ICON, ink),
            (&icons::SCISSORS_ICON, ink),
            (&icons::COPY_ICON, ink),
            (&icons::CLIPBOARD_ICON, hover_ink),
            (&icons::TRASH_ICON, appearance.disabled_text_color()),
            (&icons::SQUARE_DASHED_ICON, ink),
        ]) {
            menu_icon::draw(
                canvas,
                &fonts,
                row.rect(MENU_WIDTH as f32),
                &mut menu_icon::new(definition),
                color,
            )?;
        }

        let expected = rgba(canvas, height)?;
        // Each glyph must leave visible ink in the leading column. The inner
        // part of the row excludes the rounded panel corners on all backends.
        for entry in &menu.rows {
            let Some((action, _)) = &entry.item else {
                continue;
            };
            let row = entry.rect(MENU_WIDTH as f32);
            const INSET: usize = 6;
            const RGBA_BYTES: usize = 4;
            let mut saw_ink = false;
            for y in row.top as usize + INSET..row.bottom as usize - INSET {
                let start = (y * MENU_WIDTH as usize + INSET) * RGBA_BYTES;
                let end = (y * MENU_WIDTH as usize + label_x(true) as usize) * RGBA_BYTES;
                let scanline = &actual[start..end];
                assert_eq!(scanline, &expected[start..end], "{appearance:?}, y={y}");
                let (pixels, _) = scanline.as_chunks::<RGBA_BYTES>();
                saw_ink |= pixels.iter().any(|pixel| pixel != &pixels[0]);
            }

            assert!(saw_ink, "missing {action:?} in {appearance:?}");
        }
    }

    Ok(())
}

#[test]
fn fixed_rows_preserve_action_order_and_disabled_click_behavior() {
    let mut popup = popup();
    popup.request.state.can_cut = false;
    popup.request.state.can_delete = false;

    for (index, expected) in [
        Some((Action::Undo, true)),
        Some((Action::Redo, true)),
        None,
        Some((Action::Cut, false)),
        Some((Action::Copy, true)),
        Some((Action::Paste, true)),
        Some((Action::Delete, false)),
        None,
        Some((Action::SelectAll, true)),
    ]
    .into_iter()
    .enumerate()
    {
        let row = popup.rows[index].rect(MENU_WIDTH as f32);
        let center = Point::new(row.center_x(), row.center_y());
        assert_eq!(popup.hit_test(center), Some(index));
        popup.handle_cursor_moved(center);
        let cursor = if expected.is_some_and(|(_, enabled)| enabled) {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        };
        assert_eq!(popup.cursor_icon(), cursor, "row {index}");
        popup.handle_cursor_moved(Point::new(row.center_x(), row.top));
        assert_eq!(popup.cursor_icon(), cursor, "top edge of row {index}");
        let press = popup.menu_mouse_input(ElementState::Pressed, MouseButton::Left, None);
        assert!(press.result.is_none() && !press.should_close());
        let update = popup.menu_mouse_input(ElementState::Released, MouseButton::Left, None);

        let result =
            expected.and_then(|(action, enabled)| enabled.then_some(PopupValue::TextInput(action)));
        assert_eq!(update.should_close(), result.is_some());
        assert_eq!(update.result, result);
    }

    assert_eq!(popup.hit_test(Point::new(-1.0, -1.0)), None);
}

#[test]
fn cursor_follows_the_physical_pointer_across_keyboard_focus_and_fresh_button_positions() {
    use crate::interaction::events::NamedKey;

    let mut menu = popup();
    menu.request.state.can_cut = false;
    let cut = action_rect(&menu, Action::Cut).center();
    let copy = action_rect(&menu, Action::Copy).center();
    menu.handle_keyboard_input(&KeyEvent::press_for_tests(NamedKey::Home));
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);

    menu.handle_cursor_moved(cut);
    menu.handle_keyboard_input(&KeyEvent::press_for_tests(NamedKey::End));
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);

    // Button events carry their own position, including the first after
    // entering a popup. A release can land elsewhere without a motion event.
    menu.menu_mouse_input(ElementState::Pressed, MouseButton::Left, Some(copy));
    assert_eq!(menu.cursor_icon(), CursorIcon::Pointer);
    let release = menu.menu_mouse_input(ElementState::Released, MouseButton::Left, Some(cut));
    assert_eq!(release.result, None);
    assert!(!release.should_close());
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);

    menu.handle_cursor_moved(copy);
    menu.handle_cursor_left();
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);
    menu.handle_cursor_moved(Point::new(1.0, MENU_PADDING * 0.5));
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);
}

#[test]
fn context_menu_accepts_either_button_on_release_and_ignores_the_opening_release() {
    for button in [MouseButton::Left, MouseButton::Right] {
        let mut menu = popup();
        let copy = action_rect(&menu, Action::Copy).center();
        menu.handle_cursor_moved(copy);
        let opening_release = menu.menu_mouse_input(ElementState::Released, button, None);
        assert!(opening_release.result.is_none() && !opening_release.should_close());

        let press = menu.menu_mouse_input(ElementState::Pressed, button, None);
        assert!(press.result.is_none() && !press.should_close());

        let release = menu.menu_mouse_input(ElementState::Released, button, None);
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
    menu.request.state.can_redo = false;
    let mut builder = AccessibilityBuilder::new(
        "",
        Rect::from_wh(MENU_WIDTH as f32, menu.popup_height() as f32),
    );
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

    assert_eq!(
        update
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == Role::MenuItem)
            .count(),
        Action::ALL.len()
    );
    for action in Action::ALL {
        let (_, node) = item(labels.snapshot().for_action(action));
        assert_eq!(node.role(), Role::MenuItem);
        assert!(node.children().is_empty(), "the icon is decorative");
    }
    let names = labels.snapshot();
    assert!(item(&names.cut).1.is_disabled());
    assert!(!item(&names.undo).1.is_disabled());
    assert!(item(&names.redo).1.is_disabled());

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

#[test]
fn enlarged_editing_actions_share_their_painted_and_interactive_bounds() {
    let mut menu = popup();
    let appearance = theme::Appearance::Dark.with_text_scale(theme::TextScale::new(2.25).unwrap());
    menu.size_for_owner(appearance, None);
    assert!(action_rect(&menu, Action::SelectAll).height() > ACTION_HEIGHT);
    // A compact logical work area, such as a high-DPI laptop monitor.
    let area = LogicalSize::new(320.0, 250.0);
    menu.size_for_owner(appearance, Some(area));
    assert_eq!(menu.font_size, appearance.body_text_style().font_size);
    assert_eq!(menu.logical_size().width, area.width);
    let last = action_rect(&menu, Action::SelectAll);
    assert!(last.bottom <= area.height as f32);
    let index = menu.hit_test(last.center()).unwrap();
    assert_eq!(
        menu.rows[index].enabled_action(menu.request.state),
        Some(Action::SelectAll)
    );
    assert!((menu.popup_height() - area.height).abs() < 0.001);
    for row in &menu.rows {
        if row.item.is_none() {
            assert_eq!(row.rect(area.width as f32).height(), SEPARATOR_HEIGHT);
        }
    }
}
