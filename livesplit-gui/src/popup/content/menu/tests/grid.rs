//! Windowless spatial navigation and activation of menu icon grids.
//!
//! Fixtures supply enabled states and action IDs; timer policy and native focus
//! belong to their callers. No fonts, display or live timer participates here.

use crate::{
    PopupValue,
    graphics::icons::PLUS_ICON,
    popup::content::menu::{layout::action_grid_button_rects, tests::*},
};

#[test]
fn arrows_follow_grid_geometry_then_return_to_surrounding_menu_rows() {
    let queue = PopupCommandQueue::new();
    let mut menu = grid_menu(&queue, &[true; 6], 3);

    for (named, row, button) in [
        (NamedKey::ArrowDown, 0, Some(0)),
        (NamedKey::ArrowRight, 0, Some(1)),
        (NamedKey::ArrowRight, 0, Some(2)),
        (NamedKey::ArrowRight, 0, Some(2)),
        (NamedKey::ArrowDown, 0, Some(5)),
        (NamedKey::ArrowLeft, 0, Some(4)),
        (NamedKey::ArrowLeft, 0, Some(3)),
        (NamedKey::ArrowLeft, 0, Some(3)),
        (NamedKey::ArrowUp, 0, Some(0)),
        (NamedKey::ArrowUp, 1, None),
        (NamedKey::ArrowUp, 0, Some(5)),
        (NamedKey::ArrowDown, 1, None),
        (NamedKey::ArrowDown, 0, Some(0)),
    ] {
        let update = menu.handle_keyboard_input(&key(named));
        assert!(!update.should_close() && !update.redraw_owner);
        assert_eq!(update.result, None);
        assert_eq!(menu.keyboard_index(), Some(row));
        assert_eq!(menu.keyboard_grid_button(0), button, "{named:?}");
        assert!(queue.drain().is_empty());
    }
}

#[test]
fn every_enabled_grid_button_can_be_focused_and_activated_with_enter() {
    let queue = PopupCommandQueue::new();

    for target in 0..6 {
        let mut menu = grid_menu(&queue, &[true; 6], 3);
        menu.handle_keyboard_input(&key(NamedKey::Home));

        for _ in 0..target % 3 {
            menu.handle_keyboard_input(&key(NamedKey::ArrowRight));
        }

        for _ in 0..target / 3 {
            menu.handle_keyboard_input(&key(NamedKey::ArrowDown));
        }

        assert_eq!(menu.keyboard_grid_button(0), Some(target));
        let update = menu.handle_keyboard_input(&key(NamedKey::Enter));
        assert_eq!(update.close, PopupClose::Hierarchy);
        assert!(update.redraw_owner);
        assert_eq!(update.result, Some(PopupValue::Menu(target)));
        assert!(queue.drain().is_empty());
    }
}

#[test]
fn disabled_buttons_are_skipped_and_entry_uses_the_directional_enabled_edge() {
    let queue = PopupCommandQueue::new();
    let mut menu = grid_menu(&queue, &[false, true, true, true, false, true], 3);

    for (named, button) in [
        (NamedKey::ArrowDown, Some(1)),
        (NamedKey::ArrowLeft, Some(1)),
        (NamedKey::ArrowDown, Some(3)), // Nearest column; ties choose the left cell.
        (NamedKey::ArrowRight, Some(5)),
        (NamedKey::ArrowUp, Some(2)),
        (NamedKey::Home, Some(1)),
        (NamedKey::ArrowUp, None),
        (NamedKey::ArrowUp, Some(5)),
    ] {
        menu.handle_keyboard_input(&key(named));
        assert_eq!(menu.keyboard_grid_button(0), button, "{named:?}");
    }

    for enabled in [&[][..], &[false; 6][..]] {
        let mut menu = grid_menu(&queue, enabled, 3);

        for named in [
            NamedKey::Home,
            NamedKey::ArrowDown,
            NamedKey::ArrowUp,
            NamedKey::End,
        ] {
            menu.handle_keyboard_input(&key(named));
            assert_eq!(menu.keyboard_index(), Some(1));
            assert_eq!(menu.keyboard_grid_button(0), None);
        }
    }

    assert!(queue.drain().is_empty());
}

#[test]
fn pure_grid_scans_handle_empty_disabled_ragged_and_degenerate_column_counts() {
    let buttons: Vec<_> = [true, false, true, false, false, false, false, true]
        .into_iter()
        .enumerate()
        .map(|(id, enabled)| PopupMenuButton {
            enabled,
            ..PopupMenuButton::action(id, &PLUS_ICON, "fixture.action", "")
        })
        .collect();
    use RowDirection::{Next, Previous};

    assert_eq!(
        grid_navigation::vertical_neighbor(&buttons, 3, 2, Next),
        Some(7)
    );

    assert_eq!(
        grid_navigation::vertical_neighbor(&buttons, 3, 7, Previous),
        Some(0)
    );

    assert_eq!(
        grid_navigation::horizontal_neighbor(&buttons, 3, 0, Next),
        Some(2)
    );

    assert_eq!(
        grid_navigation::horizontal_neighbor(&buttons, 3, 2, Next),
        None
    );

    for direction in [Next, Previous] {
        assert_eq!(
            grid_navigation::horizontal_neighbor(&[], 0, 0, direction),
            None
        );

        assert_eq!(
            grid_navigation::vertical_neighbor(&[], 0, 0, direction),
            None
        );

        assert_eq!(
            grid_navigation::vertical_neighbor(&buttons, 3, usize::MAX, direction),
            None
        );

        assert_eq!(
            grid_navigation::vertical_neighbor(&buttons, usize::MAX, 0, direction),
            None
        );
    }

    assert_eq!(
        grid_navigation::vertical_neighbor(&buttons, 0, 0, Next),
        Some(2)
    );

    assert_eq!(
        grid_navigation::horizontal_neighbor(&buttons, 0, 0, Next),
        None
    );

    assert_eq!(
        grid_navigation::horizontal_neighbor(&buttons, usize::MAX, 0, Next),
        Some(2)
    );
}

#[test]
fn pointer_takeover_replaces_grid_focus_and_escape_does_not_activate() {
    let queue = PopupCommandQueue::new();
    let mut menu = grid_menu(&queue, &[true, false, true], 3);
    menu.handle_keyboard_input(&key(NamedKey::Home));

    assert_eq!(
        menu.handle_keyboard_input(&key(NamedKey::Escape)).close,
        PopupClose::Subtree
    );

    let PopupMenuEntry::ButtonGrid { columns, buttons } = &menu.rows.entries()[0] else {
        panic!("the fixture starts with a grid");
    };

    let rects: Vec<_> = action_grid_button_rects(
        menu.item_rect(0, menu.logical_width as f32),
        *columns,
        buttons,
    )
    .collect();

    let gap = Point::new((rects[0].right + rects[1].left) * 0.5, rects[0].center_y());
    menu.handle_cursor_moved(gap);
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);
    menu.handle_cursor_moved(rects[1].center());
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);
    assert_eq!(menu.keyboard_grid_button(0), None);

    assert!(
        !menu
            .handle_keyboard_input(&key(NamedKey::Enter))
            .should_close()
    );

    menu.handle_cursor_moved(rects[2].center());
    assert_eq!(menu.cursor_icon(), CursorIcon::Pointer);
    let press = menu.menu_mouse_input(ElementState::Pressed, MouseButton::Left, None);
    assert!(press.result.is_none() && !press.should_close());
    let update = menu.menu_mouse_input(ElementState::Released, MouseButton::Left, None);
    assert_eq!(update.close, PopupClose::Hierarchy);
    assert_eq!(update.result, Some(PopupValue::Menu(2)));
    assert!(queue.drain().is_empty());
}
