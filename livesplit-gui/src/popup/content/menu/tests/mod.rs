//! Windowless menu navigation policy and keyboard effects.
//!
//! Fixtures own their command queue and menu model. No native owner, fonts or
//! clipboard service participates; popup opening and platform focus stay outside.

use crate::{
    PopupCommandQueue, PopupValue,
    appearance::theme::{Appearance, LiveAppearance, Motion},
    graphics::icons::PLUS_ICON,
    host::window::anchor::PopupAnchor,
    interaction::events::{Key, KeyLocation, MouseButton, NamedKey, PhysicalKey},
    popup::{
        PopupClose,
        commands::{PopupCommand, PopupOpen},
        content::menu::{layout::menu_control_rect, *},
    },
    widgets::{PopupMenuButton, PopupMenuInitialSelection},
};

mod accessibility;
mod grid;
mod layout;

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

        assert_eq!(Some(owner_window_id), menu.surface.window_id);
        assert!(request.is_submenu() && source_id.matches(menu.submenu_source().unwrap()));
        let mut child = MenuPopup::new(*request, None, menu.appearance.clone(), producer, false);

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
    let point = menu.item_rect(0, menu.logical_width as f32).center();
    let release = menu.menu_mouse_input(ElementState::Released, MouseButton::Right, Some(point));
    assert!(!release.redraw_popup && !release.should_close());
    assert!(
        queue.drain().is_empty(),
        "the opening release must leave the submenu closed"
    );
    assert!(menu.handle_cursor_moved(point).redraw_popup);
    assert_eq!(menu.open_submenu_index(), Some(0));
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

    let child = MenuPopup::new(*request, None, menu.appearance.clone(), producer, false);

    assert_eq!(
        child.keyboard_index(),
        None,
        "pointer opening has no keyboard cursor"
    );
}

#[test]
fn initial_submenu_focus_skips_disabled_rows_without_opening_a_descendant() {
    let queue = PopupCommandQueue::new();
    let mut parent = open_menu(
        &queue,
        menu_request(vec![PopupMenuEntry::submenu(
            "fixture.parent",
            [
                PopupMenuEntry::header("fixture.header"),
                PopupMenuEntry::disabled_action(1, "fixture.disabled"),
                PopupMenuEntry::submenu(
                    "fixture.nested",
                    [PopupMenuEntry::action(2, "fixture.action")],
                ),
            ],
        )]),
        Appearance::Dark,
    );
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

    let mut child = MenuPopup::new(*request, None, parent.appearance.clone(), producer, false);
    child.surface.window_id = parent.surface.window_id;
    assert_eq!(child.keyboard_index(), Some(2));
    assert!(child.submenu.is_none());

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
        let source = menu.submenu_source().cloned().unwrap();
        assert_eq!(queue.drain().len(), 1);
        let update = menu.handle_keyboard_input(&key(named));
        assert!(update.redraw_popup && !update.should_close() && !update.redraw_owner);
        assert_eq!(update.result, None);
        assert!(matches!(
            &queue.drain()[..],
            [PopupCommand::Close { source_id }] if source_id.matches(&source)
        ));
        assert!(menu.submenu.is_none());
    }
}

pub(crate) fn toggle_menu(queue: &PopupCommandQueue, selected: MenuToggleSide) -> MenuPopup {
    open_menu(
        queue,
        menu_request(vec![PopupMenuEntry::toggle(
            10,
            "fixture.left",
            20,
            "fixture.right",
            selected,
        )]),
        Appearance::Dark,
    )
}

pub(crate) fn grid_menu(queue: &PopupCommandQueue, enabled: &[bool], columns: usize) -> MenuPopup {
    open_menu(
        queue,
        menu_request(vec![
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
        ]),
        Appearance::Dark,
    )
}

#[test]
fn toggle_arrows_only_move_focus_enter_commits_and_escape_discards() {
    for selected in [MenuToggleSide::Left, MenuToggleSide::Right] {
        for (named, side, action) in [
            (NamedKey::ArrowLeft, MenuToggleSide::Left, 10),
            (NamedKey::ArrowRight, MenuToggleSide::Right, 20),
        ] {
            let queue = PopupCommandQueue::new();
            let mut menu = toggle_menu(&queue, selected);
            let original = menu.rows.entries().to_vec();
            menu.handle_keyboard_input(&key(NamedKey::Home));

            assert_eq!(menu.keyboard_toggle_side(0), Some(selected));

            for _ in 0..2 {
                let update = menu.handle_keyboard_input(&key(named));
                assert!(!update.should_close() && !update.redraw_owner);
                assert_eq!(update.result, None);
                assert_eq!(menu.keyboard_toggle_side(0), Some(side));
                assert!(queue.drain().is_empty());
                assert!(menu.rows.entries() == original);
            }

            let commit = menu.handle_keyboard_input(&key(NamedKey::Enter));
            assert_eq!(commit.close, PopupClose::Hierarchy);
            assert!(commit.redraw_owner);
            assert_eq!(commit.result, Some(PopupValue::Menu(action)));

            let mut cancelled = toggle_menu(&queue, selected);
            cancelled.handle_keyboard_input(&key(NamedKey::Home));
            cancelled.handle_keyboard_input(&key(named));

            assert_eq!(
                cancelled
                    .handle_keyboard_input(&key(NamedKey::Escape))
                    .close,
                PopupClose::Subtree
            );

            assert!(cancelled.rows.entries() == original);
        }
    }
}

#[test]
fn leaving_a_toggle_discards_its_draft_and_pointer_clicks_commit_on_release() {
    let queue = PopupCommandQueue::new();
    let mut menu = open_menu(
        &queue,
        menu_request(vec![
            PopupMenuEntry::toggle(
                10,
                "fixture.left",
                20,
                "fixture.right",
                MenuToggleSide::Left,
            ),
            PopupMenuEntry::action(30, "fixture.next"),
        ]),
        Appearance::Dark,
    );
    menu.handle_keyboard_input(&key(NamedKey::Home));
    menu.handle_keyboard_input(&key(NamedKey::ArrowRight));
    menu.handle_keyboard_input(&key(NamedKey::ArrowDown));
    assert_eq!(menu.keyboard_index(), Some(1));
    assert_eq!(menu.keyboard_toggle_side(0), None);
    menu.handle_keyboard_input(&key(NamedKey::ArrowUp));
    assert_eq!(menu.keyboard_toggle_side(0), Some(MenuToggleSide::Left));
    // Pointer movement takes over focus and clicking the right half applies it
    // on release, regardless of the discarded keyboard draft.
    let rect = menu_control_rect(menu.item_rect(0, menu.logical_width as f32));
    let margin = Point::new(rect.left * 0.5, rect.center_y());
    menu.handle_cursor_moved(margin);
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);
    menu.menu_mouse_input(ElementState::Pressed, MouseButton::Left, Some(margin));
    let click = menu.menu_mouse_input(ElementState::Released, MouseButton::Left, Some(margin));
    assert!(!click.should_close() && click.result.is_none());

    menu.handle_cursor_moved(Point::new(
        rect.right - rect.width() * 0.25,
        rect.center_y(),
    ));
    assert_eq!(menu.keyboard_toggle_side(0), None);
    assert_eq!(menu.cursor_icon(), CursorIcon::Pointer);
    let press = menu.menu_mouse_input(ElementState::Pressed, MouseButton::Left, None);
    assert!(press.result.is_none() && !press.should_close());
    let click = menu.menu_mouse_input(ElementState::Released, MouseButton::Left, None);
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
        PopupMenuEntry::toggle(30, "module.left", 31, "module.right", MenuToggleSide::Left),
    ];
    let queue = PopupCommandQueue::new();

    let mut menu = MenuPopup::new(
        PopupMenuPopupRequest {
            entries,
            anchor: PopupAnchor::Point(Point::new(0.0, 0.0)),
            screen_position: PhysicalPosition::new(0, 0),
            logical_width: 200.0,

            max_logical_height: None,
            initial_selection: PopupMenuInitialSelection::None,
        },
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
        false,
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

    // A menu without an eligible row keeps no keyboard selection.
    let mut menu = MenuPopup::new(
        PopupMenuPopupRequest {
            entries: vec![
                PopupMenuEntry::Separator,
                PopupMenuEntry::disabled_action(40, "disabled"),
            ],
            anchor: PopupAnchor::Point(Point::new(0.0, 0.0)),
            screen_position: PhysicalPosition::new(0, 0),
            logical_width: 200.0,

            max_logical_height: None,
            initial_selection: PopupMenuInitialSelection::None,
        },
        None,
        LiveAppearance::new(Appearance::Dark).reader(),
        queue.producer(),
        false,
    );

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

#[test]
fn text_scale_resizes_menu_hit_targets_and_scrolls_the_last_action_into_view() {
    let queue = PopupCommandQueue::new();
    let base = navigable_menu(&queue);
    let default_height = base.item_rect(1, 240.0).height();
    let scale = TextScale::new(2.25).unwrap();
    let mut large = open_menu(
        &queue,
        PopupMenuPopupRequest {
            max_logical_height: Some(120.0),
            ..menu_request(navigable_entries())
        },
        Appearance::Dark.with_text_scale(scale),
    );
    assert_eq!(
        large.item_rect(1, 240.0).height(),
        scale.apply(default_height)
    );
    assert_eq!(large.popup_height(), 120.0);
    large.handle_keyboard_input(&key(NamedKey::End));
    let last = large.item_rect(2, 240.0);
    assert!(large.scroll_offset > 0.0);
    assert!(last.bottom <= large.rows_viewport(240.0).bottom);
    assert_eq!(large.hit_test(last.center()), Some(2));
}

fn navigable_menu(queue: &PopupCommandQueue) -> MenuPopup {
    open_menu(queue, menu_request(navigable_entries()), Appearance::Dark)
}

/// A submenu, an action and another submenu.
fn navigable_entries() -> Vec<PopupMenuEntry> {
    vec![
        PopupMenuEntry::submenu(
            "fixture.first",
            [PopupMenuEntry::action(10, "fixture.child")],
        ),
        PopupMenuEntry::action(20, "fixture.middle"),
        PopupMenuEntry::submenu(
            "fixture.last",
            [PopupMenuEntry::action(30, "fixture.child")],
        ),
    ]
}

/// The request of a 240 wide root menu holding `entries`, opened by the
/// pointer. Fixtures adjust its other fields before opening it.
pub(crate) fn menu_request(entries: Vec<PopupMenuEntry>) -> PopupMenuPopupRequest {
    PopupMenuPopupRequest {
        entries,
        anchor: PopupAnchor::Point(Point::new(0.0, 0.0)),
        screen_position: PhysicalPosition::new(0, 0),
        logical_width: 240.0,

        max_logical_height: None,
        initial_selection: PopupMenuInitialSelection::None,
    }
}

/// A menu opened from `request` in `appearance`. A menu's rows and text
/// scale are fixed when it opens, so fixtures choose them in the request and
/// the appearance rather than changing them on an open menu.
pub(crate) fn open_menu(
    queue: &PopupCommandQueue,
    request: PopupMenuPopupRequest,
    appearance: Appearance,
) -> MenuPopup {
    let mut menu = MenuPopup::new(
        request,
        None,
        LiveAppearance::new(appearance).reader(),
        queue.producer(),
        false,
    );

    // An opaque owner identity lets real child requests reach the test queue;
    // omitting it would hide accidental submenu opening behind a failed request.
    menu.surface.window_id = Some(WindowId::from_raw(1));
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

        assert!(menu.submenu.is_none());
    }
}

/// `rows` actions, or submenus with `submenus`, each with its index as ID.
fn long_rows(rows: usize, submenus: bool) -> Vec<PopupMenuEntry> {
    (0..rows)
        .map(|row| {
            if submenus {
                PopupMenuEntry::submenu("module.row", [PopupMenuEntry::action(row, "module.child")])
            } else {
                PopupMenuEntry::action(row, "module.row")
            }
        })
        .collect()
}

/// A menu of `rows` actions, or submenus with `submenus`, that may be
/// `limit` logical pixels tall.
fn long_menu(queue: &PopupCommandQueue, rows: usize, submenus: bool, limit: f64) -> MenuPopup {
    long_menu_with(
        queue,
        long_rows(rows, submenus),
        limit,
        Appearance::Dark,
        false,
    )
}

/// A 200 wide menu of `entries` that may be `limit` logical pixels tall,
/// painted and moving as `appearance` says, and opened as on a platform
/// whose wheel notches glide where `wheel_glides` is set.
fn long_menu_with(
    queue: &PopupCommandQueue,
    entries: Vec<PopupMenuEntry>,
    limit: f64,
    appearance: Appearance,
    wheel_glides: bool,
) -> MenuPopup {
    MenuPopup::new(
        PopupMenuPopupRequest {
            entries,
            anchor: PopupAnchor::Point(Point::new(0.0, 0.0)),
            screen_position: PhysicalPosition::new(0, 0),
            logical_width: 200.0,
            max_logical_height: Some(limit),

            initial_selection: PopupMenuInitialSelection::None,
        },
        None,
        LiveAppearance::new(appearance).reader(),
        queue.producer(),
        wheel_glides,
    )
}

/// One wheel line toward the end (negative) or the start (positive).
fn wheel(lines: f32) -> MouseScrollDelta {
    MouseScrollDelta::wheel_steps(0.0, lines)
}

/// 20 action rows of 32 and the padding are 652 tall; the menu may be 200,
/// so it scrolls by 452 at most.
const LONG_MENU_SCROLL: f32 = 20.0 * 32.0 + 2.0 * MENU_PADDING - 200.0;

#[test]
fn command_cursor_tracks_the_row_under_a_stationary_pointer() {
    let queue = PopupCommandQueue::new();
    let mut entries = long_rows(20, false);
    entries[1] = PopupMenuEntry::disabled_action(1, "module.disabled");
    entries[2] = PopupMenuEntry::separator();
    entries[3] = PopupMenuEntry::header("module.header");
    let mut menu = long_menu_with(&queue, entries, 200.0, Appearance::Dark, false);
    let point = menu.item_rect(0, 200.0).center();
    menu.handle_cursor_moved(point);
    assert_eq!(menu.cursor_icon(), CursorIcon::Pointer);

    let disabled = menu.item_rect(1, 200.0);
    menu.handle_cursor_moved(Point::new(disabled.center_x(), disabled.top));
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);
    menu.handle_cursor_moved(point);

    menu.handle_mouse_wheel(&wheel(-1.0), ScrollSource::Wheel);
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);
    menu.menu_mouse_input(ElementState::Pressed, MouseButton::Left, Some(point));
    let click = menu.menu_mouse_input(ElementState::Released, MouseButton::Left, Some(point));
    assert!(!click.should_close() && click.result.is_none());

    for row in [2, 3] {
        menu.handle_cursor_moved(menu.item_rect(row, 200.0).center());
        assert_eq!(menu.cursor_icon(), CursorIcon::Default);
    }

    // End scrolls an enabled row under the pointer. The keyboard's active
    // row is elsewhere; the cursor and click still describe the physical hit.
    menu.handle_keyboard_input(&key(NamedKey::End));
    assert_ne!(
        menu.keyboard_index(),
        menu.hit_test(menu.pointer.position().unwrap())
    );
    assert_eq!(menu.cursor_icon(), CursorIcon::Pointer);
    menu.handle_cursor_left();
    assert_eq!(menu.cursor_icon(), CursorIcon::Default);
}

#[test]
fn shrinking_the_menu_clears_a_clipped_hover_and_preserves_keyboard_selection() {
    let queue = PopupCommandQueue::new();

    for keyboard in [false, true] {
        let mut menu = long_menu(&queue, 20, false, 200.0);
        let point = menu.item_rect(2, 200.0).center();
        menu.handle_cursor_moved(point);
        assert_eq!(menu.hovered_index, Some(2));
        if keyboard {
            menu.handle_keyboard_input(&key(NamedKey::Home));
        }

        menu.limit_height(f64::from(point.y));
        assert_eq!(menu.cursor_icon(), CursorIcon::Default);
        assert_eq!(menu.hovered_index, None);
        assert_eq!(menu.keyboard_index(), keyboard.then_some(0));
    }
}

#[test]
fn a_menu_taller_than_its_limit_scrolls_its_rows() {
    let queue = PopupCommandQueue::new();
    let mut menu = long_menu(&queue, 20, false, 200.0);
    assert_eq!(menu.popup_height(), 200.0);

    let first_row = Point::new(10.0, MENU_PADDING + 16.0);
    menu.handle_cursor_moved(first_row);
    assert_eq!(menu.hovered_index, Some(0));

    // One line moves the rows by one under the still pointer.
    assert!(
        menu.handle_mouse_wheel(&wheel(-1.0), ScrollSource::Wheel)
            .redraw_popup
    );
    assert_eq!(menu.hovered_index, Some(1));

    // Scrolling stops with the last row at the bottom...
    menu.handle_mouse_wheel(&wheel(-100.0), ScrollSource::Wheel);
    assert_eq!(menu.scroll_offset, LONG_MENU_SCROLL);
    assert_eq!(
        menu.hit_test(Point::new(10.0, 200.0 - MENU_PADDING - 16.0)),
        Some(19)
    );
    // ...and rows scrolled under the padding are not hit there.
    assert_eq!(menu.hit_test(Point::new(10.0, MENU_PADDING / 2.0)), None);
    assert!(
        !menu
            .handle_mouse_wheel(&wheel(-1.0), ScrollSource::Wheel)
            .redraw_popup
    );

    // Back at the start, the first row is at the top again.
    menu.handle_mouse_wheel(&wheel(100.0), ScrollSource::Wheel);
    assert_eq!(menu.scroll_offset, 0.0);
    assert_eq!(menu.hit_test(first_row), Some(0));
}

#[test]
fn wheel_notches_glide_with_full_motion_and_land_at_once_with_reduced_motion() {
    let queue = PopupCommandQueue::new();
    let first_row = Point::new(10.0, MENU_PADDING + 16.0);

    for motion in [Motion::Full, Motion::Reduced] {
        let appearance = Appearance::Dark.with_motion(motion);
        let mut menu = long_menu_with(&queue, long_rows(20, false), 200.0, appearance, true);
        menu.handle_cursor_moved(first_row);
        assert_eq!(menu.hovered_index, Some(0));

        // A notch glides where the platform glides notches and motion is
        // not reduced; the rows then only move on the frames that follow.
        menu.handle_mouse_wheel(&wheel(-1.0), ScrollSource::Wheel);
        let glides = wheel::GLIDES && motion == Motion::Full;
        assert_eq!(menu.frame_request().animation, glides, "{motion:?}");

        if glides {
            assert_eq!(menu.scroll_offset, 0.0);
            let start = Instant::now();
            menu.advance_glide(start);
            menu.advance_glide(start + Duration::from_millis(100));
            let halfway = menu.scroll_offset;
            assert!(halfway > 0.0 && halfway < WHEEL_LINE_HEIGHT, "{halfway}");
            menu.advance_glide(start + Duration::from_secs(1));
            assert!(!menu.frame_request().animation);
        }

        // Either way the rows end one line further, and the still pointer
        // is over the next row.
        assert_eq!(menu.scroll_offset, WHEEL_LINE_HEIGHT, "{motion:?}");
        assert_eq!(menu.hovered_index, Some(1), "{motion:?}");
    }
}

#[test]
fn touchpad_scrolling_stops_a_glide_and_moves_the_rows_at_once() {
    // Only a platform whose notches glide can have a glide to interrupt.
    if !wheel::GLIDES {
        return;
    }

    let queue = PopupCommandQueue::new();
    let mut menu = long_menu_with(&queue, long_rows(20, false), 200.0, Appearance::Dark, true);
    menu.handle_mouse_wheel(&wheel(-1.0), ScrollSource::Wheel);
    assert!(menu.frame_request().animation);

    let smooth = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -10.0));
    assert!(
        menu.handle_mouse_wheel(&smooth, ScrollSource::Touchpad)
            .redraw_popup
    );
    assert!(!menu.frame_request().animation);
    assert_eq!(menu.scroll_offset, 10.0);
}

#[test]
fn a_glide_and_a_submenu_switch_deadline_share_one_frame_request() {
    if !wheel::GLIDES {
        return;
    }

    let queue = PopupCommandQueue::new();
    let mut menu = long_menu_with(&queue, long_rows(20, true), 200.0, Appearance::Dark, true);
    let moved = Instant::now();
    menu.submenu = Some(OpenSubmenu {
        aim: Some(SubmenuAim {
            origin: Point::default(),
            moved,
        }),
        ..OpenSubmenu::requested(0, PopupSourceId::new(), Rect::default())
    });
    menu.handle_mouse_wheel(&wheel(-1.0), ScrollSource::Wheel);

    // While the rows glide, the runner must still wake for the pending
    // submenu switch rather than lose it to the animation.
    let request = menu.frame_request();
    assert!(request.animation);
    assert_eq!(request.deadline, Some(moved + SUBMENU_AIM_TIMEOUT));

    menu.advance_glide(moved);
    menu.advance_glide(moved + Duration::from_secs(1));
    assert!(!menu.frame_request().animation);
}

#[test]
fn keyboard_selection_stops_a_glide() {
    // The glide is pushed directly, so platforms whose notches land at once
    // check this too.
    let queue = PopupCommandQueue::new();
    let mut menu = long_menu(&queue, 20, false, 200.0);
    menu.handle_cursor_moved(Point::new(10.0, MENU_PADDING + 16.0));

    // Keyboard selection reveals its row, an explicit move that stops the
    // glide instead of letting a later frame return selection to the pointer.
    let max = menu.max_scroll_offset();
    menu.glide.push(WHEEL_LINE_HEIGHT, menu.scroll_offset, max);
    menu.handle_keyboard_input(&key(NamedKey::ArrowDown));
    assert!(!menu.frame_request().animation);
    assert!(menu.keyboard_index().is_some());
}

#[test]
fn a_toggle_side_chosen_during_a_glide_is_the_one_enter_activates() {
    let queue = PopupCommandQueue::new();
    let toggles = (0..20)
        .map(|row| {
            PopupMenuEntry::toggle(
                2 * row,
                "fixture.left",
                2 * row + 1,
                "fixture.right",
                MenuToggleSide::Left,
            )
        })
        .collect();
    let mut menu = long_menu_with(&queue, toggles, 200.0, Appearance::Dark, false);
    menu.handle_cursor_moved(Point::new(10.0, MENU_PADDING + 16.0));
    assert_eq!(menu.hovered_index, Some(0));

    // A frame after the arrow key must not hand the selection back to the
    // still pointer, which would leave Enter activating another choice.
    let max = menu.max_scroll_offset();
    menu.glide.push(WHEEL_LINE_HEIGHT, menu.scroll_offset, max);
    menu.handle_keyboard_input(&key(NamedKey::ArrowRight));
    assert!(!menu.frame_request().animation);
    menu.advance_glide(Instant::now() + Duration::from_secs(1));

    let commit = menu.handle_keyboard_input(&key(NamedKey::Enter));
    assert_eq!(commit.result, Some(PopupValue::Menu(1)));
}

#[test]
fn a_submenu_entered_during_a_glide_stays_open() {
    for named in [NamedKey::ArrowRight, NamedKey::Enter] {
        let queue = PopupCommandQueue::new();
        let mut menu = long_menu(&queue, 20, true, 200.0);
        // An owner id lets the submenu request go out without a native window.
        menu.surface.window_id = Some(WindowId::from_raw(44));
        menu.handle_keyboard_input(&key(NamedKey::Home));
        assert_eq!(menu.keyboard_index(), Some(0));

        // The rows would move on the next frame and close the submenu the
        // user just entered, as moving rows close one opened by hovering.
        let max = menu.max_scroll_offset();
        menu.glide.push(WHEEL_LINE_HEIGHT, menu.scroll_offset, max);
        menu.handle_keyboard_input(&key(named));
        assert!(menu.submenu.is_some(), "{named:?}");
        assert!(!menu.frame_request().animation, "{named:?}");

        menu.advance_glide(Instant::now() + Duration::from_secs(1));
        assert!(menu.submenu.is_some(), "{named:?}");
        assert_eq!(menu.scroll_offset, 0.0);
    }
}

#[test]
fn the_pointer_hits_the_row_item_rect_reports_in_a_scrolled_mixed_menu() {
    let queue = PopupCommandQueue::new();
    // Headers and separators are shorter than actions, so every later row's
    // offset depends on the sum of differing heights before it.
    let mut entries = long_rows(20, false);
    entries[2] = PopupMenuEntry::header("module.header");
    entries[5] = PopupMenuEntry::separator();
    entries[11] = PopupMenuEntry::separator();
    let mut menu = long_menu_with(&queue, entries, 200.0, Appearance::Dark, false);
    menu.handle_mouse_wheel(&wheel(-3.0), ScrollSource::Wheel);
    assert!(menu.scroll_offset > 0.0);

    let viewport = menu.rows_viewport(200.0);

    for index in 0..menu.rows.entries().len() {
        let row = menu.item_rect(index, 200.0);
        let interactive = !matches!(
            menu.rows.entries()[index],
            PopupMenuEntry::Header { .. } | PopupMenuEntry::Separator
        );

        // The top edge belongs to the row itself, so this also checks that
        // the hit test's offsets match item_rect's exactly.
        for point in [Point::new(10.0, row.top), row.center()] {
            let expected = (interactive && viewport.contains(point)).then_some(index);
            assert_eq!(menu.hit_test(point), expected, "row {index} at {point:?}");
        }
    }
}

#[test]
fn an_action_below_a_header_owns_its_top_edge_at_a_fractional_text_scale() {
    let queue = PopupCommandQueue::new();
    let mut menu = MenuPopup::new(
        PopupMenuPopupRequest {
            entries: vec![
                PopupMenuEntry::action(0, "module.first"),
                PopupMenuEntry::header("module.header"),
                PopupMenuEntry::action(1, "module.second"),
            ],
            anchor: PopupAnchor::Point(Point::new(0.0, 0.0)),
            screen_position: PhysicalPosition::new(0, 0),
            logical_width: 200.0,
            max_logical_height: None,
            initial_selection: PopupMenuInitialSelection::None,
        },
        None,
        LiveAppearance::new(Appearance::Dark.with_text_scale(TextScale::new(1.2).unwrap()))
            .reader(),
        queue.producer(),
        false,
    );
    // At 120% the header's rounded bottom edge lands a fraction above the
    // following action's top. A hit test that gave up at the first row whose
    // bottom lies below the pointer missed the action at its own top edge.
    menu.scroll_offset = 32.0;
    let action = menu.item_rect(2, 200.0);
    let header = menu.item_rect(1, 200.0);
    assert!(
        header.bottom > action.top,
        "fixture lost the rounding overlap"
    );

    assert_eq!(menu.hit_test(Point::new(10.0, action.top)), Some(2));
}

#[test]
fn a_menu_that_fits_does_not_scroll() {
    let queue = PopupCommandQueue::new();
    let mut menu = long_menu(&queue, 3, false, 200.0);
    assert_eq!(
        menu.popup_height(),
        f64::from(3.0 * 32.0 + 2.0 * MENU_PADDING)
    );
    assert!(
        !menu
            .handle_mouse_wheel(&wheel(-1.0), ScrollSource::Wheel)
            .redraw_popup
    );
    assert_eq!(menu.scroll_offset, 0.0);
}

#[test]
fn scrolling_reconciles_a_pointer_over_a_separator_or_keyboard_selection() {
    let queue = PopupCommandQueue::new();
    let mut entries = long_rows(20, false);
    entries[0] = PopupMenuEntry::Separator;
    let mut menu = long_menu_with(&queue, entries, 200.0, Appearance::Dark, false);
    menu.handle_cursor_moved(menu.item_rect(0, 200.0).center());
    assert_eq!(menu.hovered_index, None);
    menu.handle_keyboard_input(&key(NamedKey::ArrowDown));
    assert!(menu.keyboard_selection.is_some());
    menu.handle_mouse_wheel(&wheel(-1.0), ScrollSource::Wheel);
    assert_eq!(menu.hovered_index, Some(1));
    assert!(menu.keyboard_selection.is_none());
}

#[test]
fn keyboard_selection_scrolls_its_row_into_view() {
    let queue = PopupCommandQueue::new();
    let mut menu = long_menu(&queue, 20, false, 200.0);

    for (named, row, offset) in [
        (NamedKey::End, 19, LONG_MENU_SCROLL),
        (NamedKey::Home, 0, 0.0),
        // Up from the first row wraps around to the last.
        (NamedKey::ArrowUp, 19, LONG_MENU_SCROLL),
    ] {
        assert!(menu.handle_keyboard_input(&key(named)).redraw_popup);
        assert_eq!(menu.keyboard_index(), Some(row), "{named:?}");
        assert_eq!(menu.scroll_offset, offset, "{named:?}");

        let viewport = menu.rows_viewport(200.0);
        let rect = menu.item_rect(row, 200.0);
        assert!(rect.top >= viewport.top && rect.bottom <= viewport.bottom);
    }
}

#[test]
fn scrolling_closes_a_submenu_opened_beside_a_row_that_moved() {
    let queue = PopupCommandQueue::new();
    let mut menu = long_menu(&queue, 20, true, 200.0);
    menu.surface.window_id = Some(WindowId::from_raw(44));
    assert!(menu.open_submenu(0, PopupMenuInitialSelection::None));
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open { .. }]));

    menu.handle_mouse_wheel(&wheel(-1.0), ScrollSource::Wheel);
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));
    assert!(menu.submenu.is_none());
}

#[test]
fn menus_fit_their_monitor_with_a_margin_but_keep_a_row() {
    // 1080 pixels at 150 % are 720 logical, less 8 above and below.
    assert_eq!(menu_height_limit(1080, 1.5), 704.0);
    // A top taskbar reserves 40 physical pixels before native placement.
    assert_eq!(menu_height_limit(1040, 1.0), 1024.0);
    assert_eq!(
        menu_height_limit(20, 1.0),
        f64::from(2.0 * MENU_PADDING + 32.0)
    );
}
