//! Windowless menu navigation policy and keyboard effects.
//!
//! Fixtures own their command queue and menu model. No native owner, fonts or
//! clipboard service participates; popup opening and platform focus stay outside.

use crate::{
    PopupCommandQueue, PopupValue,
    icons::PLUS_ICON,
    input::{Key, KeyLocation, NamedKey, PhysicalKey},
    popup_runtime::{
        PopupClose,
        commands::{PopupCommand, PopupOpen},
        menu::*,
    },
    theme::{Appearance, LiveAppearance},
    widgets::PopupMenuInitialSelection,
};

mod grid;

pub(crate) fn key(named: NamedKey) -> KeyEvent {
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

#[test]
fn explicit_submenu_entry_and_pointer_hover_keep_their_opening_contracts() {
    for named in [NamedKey::ArrowRight, NamedKey::Enter] {
        let queue = PopupCommandQueue::new();
        let mut menu = navigable_menu(&queue);
        menu.handle_keyboard_input(&key(NamedKey::Home));
        assert!(queue.drain().is_empty());
        let update = menu.handle_keyboard_input(&key(named));
        assert!(update.redraw_popup && !update.should_close());
        let pending = queue.drain();
        let [
            PopupCommand::Open {
                popup:
                    PopupOpen::Menu {
                        source_id,
                        owner_window_id,
                        request,
                        producer,
                    },
            },
        ] = <[_; 1]>::try_from(pending)
            .unwrap_or_else(|_| panic!("explicit entry must request exactly one submenu"))
        else {
            panic!("explicit entry must open a menu");
        };

        assert_eq!(Some(owner_window_id), menu.window_id);
        assert!(request.is_submenu && source_id.matches(menu.child_source_id.as_ref().unwrap()));
        let mut child = MenuPopup::new(*request, None, menu.appearance.clone(), producer);

        assert_eq!(
            child.keyboard_index(),
            Some(0),
            "keyboard entry must highlight the first child immediately"
        );

        for exit in [NamedKey::ArrowLeft, NamedKey::Escape] {
            let update = child.handle_keyboard_input(&key(exit));
            assert_eq!(update.close, PopupClose::Subtree);
            assert!(!update.redraw_owner);
            assert_eq!(update.result, None);
            assert!(queue.drain().is_empty());
        }
    }

    let queue = PopupCommandQueue::new();
    let mut menu = navigable_menu(&queue);
    let point = menu
        .item_rect(0, menu.request.logical_width as f32)
        .center();
    assert!(menu.handle_cursor_moved(point).redraw_popup);
    assert_eq!(menu.open_submenu_index, Some(0));
    let [
        PopupCommand::Open {
            popup: PopupOpen::Menu {
                request, producer, ..
            },
        },
    ] = <[_; 1]>::try_from(queue.drain())
        .unwrap_or_else(|_| panic!("pointer hover requests one submenu"))
    else {
        panic!("pointer hover opens a menu");
    };

    let child = MenuPopup::new(*request, None, menu.appearance.clone(), producer);

    assert_eq!(
        child.keyboard_index(),
        None,
        "pointer opening has no keyboard cursor"
    );
}

#[test]
fn initial_submenu_focus_skips_disabled_rows_without_opening_a_descendant() {
    let queue = PopupCommandQueue::new();
    let mut parent = navigable_menu(&queue);
    parent.request.entries = vec![PopupMenuEntry::submenu(
        "fixture.parent",
        [
            PopupMenuEntry::header("fixture.header"),
            PopupMenuEntry::disabled_action(1, "fixture.disabled"),
            PopupMenuEntry::submenu(
                "fixture.nested",
                [PopupMenuEntry::action(2, "fixture.action")],
            ),
        ],
    )];
    parent.handle_keyboard_input(&key(NamedKey::ArrowDown));
    parent.handle_keyboard_input(&key(NamedKey::ArrowRight));
    let [
        PopupCommand::Open {
            popup: PopupOpen::Menu {
                request, producer, ..
            },
        },
    ] = <[_; 1]>::try_from(queue.drain())
        .unwrap_or_else(|_| panic!("keyboard entry requests one submenu"))
    else {
        panic!("keyboard entry opens a menu");
    };

    let mut child = MenuPopup::new(*request, None, parent.appearance.clone(), producer);
    child.window_id = parent.window_id;
    assert_eq!(child.keyboard_index(), Some(2));
    assert!(child.child_source_id.is_none());

    assert!(
        queue.drain().is_empty(),
        "initial focus must not expand nested submenus"
    );

    child.handle_keyboard_input(&key(NamedKey::Enter));

    assert_eq!(
        queue.drain().len(),
        1,
        "a second explicit entry opens the descendant"
    );
}

#[test]
fn vertical_navigation_closes_an_existing_child_without_opening_a_replacement() {
    for named in [
        NamedKey::ArrowDown,
        NamedKey::ArrowUp,
        NamedKey::Home,
        NamedKey::End,
    ] {
        let queue = PopupCommandQueue::new();
        let mut menu = navigable_menu(&queue);
        menu.handle_keyboard_input(&key(NamedKey::Home));
        menu.handle_keyboard_input(&key(NamedKey::ArrowRight));
        let source = menu.child_source_id.clone().unwrap();
        assert_eq!(queue.drain().len(), 1);
        let update = menu.handle_keyboard_input(&key(named));
        assert!(update.redraw_popup && !update.should_close() && !update.redraw_owner);
        assert_eq!(update.result, None);
        assert!(
            matches!(&queue.drain()[..], [PopupCommand::Close { source_id }] if source_id.matches(&source))
        );
        assert!(menu.child_source_id.is_none() && menu.open_submenu_index.is_none());
    }
}

pub(crate) fn toggle_menu(queue: &PopupCommandQueue, selected_right: bool) -> MenuPopup {
    let mut menu = navigable_menu(queue);
    menu.request.entries = vec![PopupMenuEntry::toggle(
        10,
        "fixture.left",
        20,
        "fixture.right",
        selected_right,
    )];
    menu
}

pub(crate) fn grid_menu(queue: &PopupCommandQueue, enabled: &[bool], columns: usize) -> MenuPopup {
    let mut menu = navigable_menu(queue);
    menu.request.entries = vec![
        PopupMenuEntry::button_grid(
            columns,
            enabled
                .iter()
                .enumerate()
                .map(|(id, &enabled)| PopupMenuButton {
                    enabled,
                    ..PopupMenuButton::action(id, &PLUS_ICON, "fixture.action", "")
                        .with_tooltip("fixture.control")
                }),
        ),
        PopupMenuEntry::action(enabled.len(), "fixture.after"),
    ];
    menu
}

#[test]
fn toggle_arrows_only_move_focus_enter_commits_and_escape_discards() {
    for selected_right in [false, true] {
        for (named, side, action) in [
            (NamedKey::ArrowLeft, MenuToggleSide::Left, 10),
            (NamedKey::ArrowRight, MenuToggleSide::Right, 20),
        ] {
            let queue = PopupCommandQueue::new();
            let mut menu = toggle_menu(&queue, selected_right);
            let original = menu.request.entries.clone();
            menu.handle_keyboard_input(&key(NamedKey::Home));

            assert_eq!(
                menu.keyboard_toggle_side(0),
                Some(if selected_right {
                    MenuToggleSide::Right
                } else {
                    MenuToggleSide::Left
                })
            );

            for _ in 0..2 {
                let update = menu.handle_keyboard_input(&key(named));
                assert!(!update.should_close() && !update.redraw_owner);
                assert_eq!(update.result, None);
                assert_eq!(menu.keyboard_toggle_side(0), Some(side));
                assert!(queue.drain().is_empty());
                assert!(menu.request.entries == original);
            }

            let commit = menu.handle_keyboard_input(&key(NamedKey::Enter));
            assert_eq!(commit.close, PopupClose::Hierarchy);
            assert!(commit.redraw_owner);
            assert_eq!(commit.result, Some(PopupValue::Menu(action)));

            let mut cancelled = toggle_menu(&queue, selected_right);
            cancelled.handle_keyboard_input(&key(NamedKey::Home));
            cancelled.handle_keyboard_input(&key(named));

            assert_eq!(
                cancelled
                    .handle_keyboard_input(&key(NamedKey::Escape))
                    .close,
                PopupClose::Subtree
            );

            assert!(cancelled.request.entries == original);
        }
    }
}

#[test]
fn leaving_a_toggle_discards_its_draft_and_pointer_clicks_commit_on_release() {
    let queue = PopupCommandQueue::new();
    let mut menu = toggle_menu(&queue, false);
    menu.request
        .entries
        .push(PopupMenuEntry::action(30, "fixture.next"));
    menu.handle_keyboard_input(&key(NamedKey::Home));
    menu.handle_keyboard_input(&key(NamedKey::ArrowRight));
    menu.handle_keyboard_input(&key(NamedKey::ArrowDown));
    assert_eq!(menu.keyboard_index(), Some(1));
    assert_eq!(menu.keyboard_toggle_side(0), None);
    menu.handle_keyboard_input(&key(NamedKey::ArrowUp));
    assert_eq!(menu.keyboard_toggle_side(0), Some(MenuToggleSide::Left));
    // Pointer movement takes over focus and clicking the right half applies it
    // on release, regardless of the discarded keyboard draft.
    let rect = menu_toggle_rect(menu.item_rect(0, menu.request.logical_width as f32));
    menu.handle_cursor_moved(Point::new(
        rect.right - rect.width() * 0.25,
        rect.center_y(),
    ));
    assert_eq!(menu.keyboard_toggle_side(0), None);
    let press = menu.handle_mouse_input(ElementState::Pressed, MouseButton::Left);
    assert!(press.result.is_none() && !press.should_close());
    let click = menu.handle_mouse_input(ElementState::Released, MouseButton::Left);
    assert_eq!(click.close, PopupClose::Hierarchy);
    assert!(click.redraw_owner);
    assert_eq!(click.result, Some(PopupValue::Menu(20)));
}

#[test]
fn row_navigation_skips_ineligible_entries_wraps_and_starts_at_directional_edge() {
    let entries = vec![
        PopupMenuEntry::header("module.header"),
        PopupMenuEntry::action(10, "module.first"),
        PopupMenuEntry::disabled_action(20, "module.disabled"),
        PopupMenuEntry::Separator,
        PopupMenuEntry::submenu("module.submenu", []),
        PopupMenuEntry::disabled_submenu("module.disabled_submenu", []),
        PopupMenuEntry::button_grid(1, []),
        PopupMenuEntry::toggle(30, "module.left", 31, "module.right", false),
    ];
    let queue = PopupCommandQueue::new();

    let mut menu = MenuPopup::new(
        PopupMenuPopupRequest {
            entries,
            logical_position: Point::new(0.0, 0.0),
            screen_position: PhysicalPosition::new(0, 0),
            logical_width: 200.0,
            is_submenu: false,
            anchor: crate::platform::windowing::PopupAnchor::Point,
            initial_selection: PopupMenuInitialSelection::None,
        },
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    for (initial, named, expected) in [
        (None, NamedKey::ArrowDown, 1),
        (None, NamedKey::ArrowUp, 7),
        (Some(1), NamedKey::ArrowDown, 4),
        (Some(4), NamedKey::ArrowDown, 7),
        (Some(7), NamedKey::ArrowDown, 1),
        (Some(1), NamedKey::ArrowUp, 7),
        (Some(2), NamedKey::ArrowDown, 1),
        (Some(usize::MAX), NamedKey::ArrowUp, 7),
        (Some(7), NamedKey::Home, 1),
        (Some(1), NamedKey::End, 7),
    ] {
        menu.select_keyboard_entry(initial);
        menu.hovered_index = Some(1);
        let update = menu.handle_keyboard_input(&key(named));
        assert!(update.redraw_popup && !update.redraw_owner && !update.should_close());
        assert_eq!(update.result, None);
        assert_eq!(menu.keyboard_index(), Some(expected));
        assert!(menu.hovered_index.is_none());
    }

    menu.request.entries = vec![
        PopupMenuEntry::Separator,
        PopupMenuEntry::disabled_action(40, "disabled"),
    ];

    for named in [
        NamedKey::ArrowDown,
        NamedKey::ArrowUp,
        NamedKey::Home,
        NamedKey::End,
    ] {
        menu.select_keyboard_entry(None);
        menu.hovered_index = None;
        assert!(!menu.handle_keyboard_input(&key(named)).redraw_popup);
        assert_eq!(menu.keyboard_index(), None);
    }

    assert!(queue.drain().is_empty());
}

fn navigable_menu(queue: &PopupCommandQueue) -> MenuPopup {
    let entries = vec![
        PopupMenuEntry::submenu(
            "fixture.first",
            [PopupMenuEntry::action(10, "fixture.child")],
        ),
        PopupMenuEntry::action(20, "fixture.middle"),
        PopupMenuEntry::submenu(
            "fixture.last",
            [PopupMenuEntry::action(30, "fixture.child")],
        ),
    ];

    let mut menu = MenuPopup::new(
        PopupMenuPopupRequest {
            entries,
            logical_position: Point::new(0.0, 0.0),
            screen_position: PhysicalPosition::new(0, 0),
            logical_width: 240.0,
            is_submenu: false,
            anchor: crate::platform::windowing::PopupAnchor::Point,
            initial_selection: PopupMenuInitialSelection::None,
        },
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
    );

    // An opaque owner identity lets real child requests reach the test queue;
    // omitting it would hide accidental submenu opening behind a failed request.
    menu.window_id = Some(WindowId::from_raw(1));
    menu
}

#[test]
fn vertical_navigation_selects_submenu_rows_without_opening_them() {
    let queue = PopupCommandQueue::new();
    let mut menu = navigable_menu(&queue);

    for (named, expected) in [
        (NamedKey::Home, 0),
        (NamedKey::ArrowDown, 1),
        (NamedKey::ArrowDown, 2),
        (NamedKey::ArrowUp, 1),
        (NamedKey::ArrowUp, 0),
        (NamedKey::End, 2),
    ] {
        let update = menu.handle_keyboard_input(&key(named));
        assert!(!update.should_close() && !update.redraw_owner);
        assert_eq!(update.result, None);
        assert_eq!(menu.selected_entry(), Some(expected));

        assert!(
            queue.drain().is_empty(),
            "{named:?} must stay in the current menu"
        );

        assert!(menu.child_source_id.is_none());
    }
}
