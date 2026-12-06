//! A menu's accessibility tree and the actions assistive technology performs
//! on it, without a window or adapter.

use crate::{
    AccessibilityBuilder, PopupValue,
    accessibility::rect_to_accesskit,
    accesskit::{Action, ActionRequest, HasPopup, Node, NodeId, Role, Toggled, TreeId},
    graphics::{Rect, icons::PLUS_ICON},
    popup::content::menu::{
        layout::{action_grid_button_rects, menu_entry_height, toggle_halves},
        tests::*,
    },
    widgets::PopupMenuButton,
};
use std::collections::HashMap;

/// A menu with one entry of every kind.
fn every_kind(queue: &PopupCommandQueue) -> MenuPopup {
    MenuPopup::new(
        PopupMenuPopupRequest {
            entries: every_kind_entries(),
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
    )
}

/// One entry of every kind: a header, three actions (one checked, one
/// disabled), a separator, a submenu, a toggle and a two-button grid.
fn every_kind_entries() -> Vec<PopupMenuEntry> {
    vec![
        PopupMenuEntry::header("fixture.header"),
        PopupMenuEntry::action(10, "fixture.action").with_tooltip("fixture.row.help"),
        PopupMenuEntry::action(11, "fixture.current")
            .with_active(true)
            .with_tooltip("fixture.current"),
        PopupMenuEntry::disabled_action(12, "fixture.disabled"),
        PopupMenuEntry::Separator,
        PopupMenuEntry::submenu(
            "fixture.submenu",
            [PopupMenuEntry::action(20, "fixture.child")],
        ),
        PopupMenuEntry::toggle(
            30,
            "fixture.left",
            31,
            "fixture.right",
            MenuToggleSide::Right,
        ),
        PopupMenuEntry::button_grid(
            2,
            [
                PopupMenuButton::action(40, &PLUS_ICON, "fixture.add", "fixture.help"),
                PopupMenuButton::disabled_action(
                    41,
                    &PLUS_ICON,
                    "fixture.unavailable",
                    "fixture.help",
                ),
            ],
        ),
    ]
}

/// The menu's tree: its nodes by label, their paths, and the focus.
struct Tree {
    nodes: Vec<(NodeId, Node)>,
    paths: HashMap<NodeId, Vec<usize>>,
    focus: NodeId,
}

impl Tree {
    #[track_caller]
    fn of(menu: &MenuPopup) -> Self {
        let mut builder = AccessibilityBuilder::new("", Rect::from_wh(200.0, 400.0));
        let children = menu.accessibility_nodes(&mut builder);
        let (update, paths) = builder.finish(children).into_parts();
        assert_eq!(update.tree_id, TreeId::ROOT);
        Self {
            nodes: update.nodes,
            paths,
            focus: update.focus,
        }
    }

    #[track_caller]
    fn node(&self, label: &str) -> (NodeId, &Node) {
        self.nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .map(|(id, node)| (*id, node))
            .unwrap_or_else(|| panic!("no node is labeled {label:?}"))
    }

    #[track_caller]
    fn path(&self, label: &str) -> Vec<usize> {
        self.paths[&self.node(label).0].clone()
    }
}

/// `action` on `id` of a menu window's tree.
fn request(action: Action, id: NodeId) -> ActionRequest {
    ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: id,
        data: None,
    }
}

#[test]
fn every_row_a_user_can_act_on_is_a_menu_item() {
    let queue = PopupCommandQueue::new();
    let menu = every_kind(&queue);
    let tree = Tree::of(&menu);

    let (_, header) = tree.node("fixture.header");
    assert_eq!(header.role(), Role::Label);

    assert_eq!(tree.node("fixture.current").1.description(), None);
    let (_, action) = tree.node("fixture.action");
    assert_eq!(action.role(), Role::MenuItem);
    assert_eq!(action.description(), Some("fixture.row.help"));
    assert!(action.supports_action(Action::Click) && !action.is_disabled());

    // The checked row, such as the open file, reads as checked.
    let (_, current) = tree.node("fixture.current");
    assert_eq!(current.role(), Role::MenuItemCheckBox);
    assert_eq!(current.toggled(), Some(Toggled::True));

    let (_, disabled) = tree.node("fixture.disabled");
    assert!(disabled.is_disabled() && !disabled.supports_action(Action::Click));

    let (_, submenu) = tree.node("fixture.submenu");
    assert_eq!(submenu.has_popup(), Some(HasPopup::Menu));
    assert_eq!(submenu.is_expanded(), Some(false));

    // A toggle's sides are radio items, the selected one checked.
    let (_, left) = tree.node("fixture.left");
    let (_, right) = tree.node("fixture.right");
    assert_eq!(left.role(), Role::MenuItemRadio);
    assert_eq!(left.toggled(), Some(Toggled::False));
    assert_eq!(right.toggled(), Some(Toggled::True));

    // A grid's buttons are items of their own, named by their labels.
    assert!(!tree.node("fixture.add").1.is_disabled());
    assert_eq!(
        tree.node("fixture.add").1.description(),
        Some("fixture.help")
    );
    assert!(tree.node("fixture.unavailable").1.is_disabled());

    // Without a keyboard selection, the menu itself has the focus.
    let menu_node = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Menu)
        .expect("the rows are in a menu");
    assert_eq!(tree.focus, menu_node.0);
    assert_eq!(menu_node.1.children().len(), 9);
}

#[test]
fn the_focus_follows_keyboard_selection_not_the_pointer() {
    let queue = PopupCommandQueue::new();
    let mut menu = every_kind(&queue);

    menu.handle_cursor_moved(menu.item_rect(1, 200.0).center());
    let tree = Tree::of(&menu);
    assert_ne!(tree.focus, tree.node("fixture.action").0);

    menu.handle_keyboard_input(&key(NamedKey::ArrowDown));
    menu.handle_keyboard_input(&key(NamedKey::ArrowDown));
    let tree = Tree::of(&menu);
    assert_eq!(tree.focus, tree.node("fixture.current").0);
}

#[test]
fn actions_do_what_the_matching_input_does() {
    let queue = PopupCommandQueue::new();
    let mut menu = every_kind(&queue);
    menu.surface.window_id = Some(WindowId::from_raw(44));
    let tree = Tree::of(&menu);
    let act = |menu: &mut MenuPopup, action, label: &str| {
        menu.handle_accessibility_request(&tree.path(label), &request(action, tree.node(label).0))
    };

    // Choosing an item closes the menu with its action, as clicking does.
    for (label, id) in [
        ("fixture.action", 10),
        ("fixture.left", 30),
        ("fixture.add", 40),
    ] {
        let update = act(&mut menu, Action::Click, label);
        assert!(update.should_close(), "{label}");
        assert_eq!(update.result, Some(PopupValue::Menu(id)), "{label}");
    }

    // Unavailable items do nothing.
    for label in ["fixture.disabled", "fixture.unavailable"] {
        let update = act(&mut menu, Action::Click, label);
        assert!(!update.should_close() && update.result.is_none(), "{label}");
    }

    // A submenu opens as Enter opens it.
    act(&mut menu, Action::Click, "fixture.submenu");
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open { .. }]));
    assert_eq!(menu.open_submenu_index(), Some(5));
    assert_eq!(
        Tree::of(&menu).node("fixture.submenu").1.is_expanded(),
        Some(true)
    );
    menu.forget_child();
    assert_eq!(
        Tree::of(&menu).node("fixture.submenu").1.is_expanded(),
        Some(false)
    );

    // Focusing an item selects it, so Enter would act on it.
    assert!(act(&mut menu, Action::Focus, "fixture.right").redraw_popup);
    let tree = Tree::of(&menu);
    assert_eq!(tree.focus, tree.node("fixture.right").0);
}

#[test]
fn submenu_expand_and_collapse_follow_the_opening_state() {
    let queue = PopupCommandQueue::new();
    let mut menu = every_kind(&queue);
    menu.surface.window_id = Some(WindowId::from_raw(44));
    let tree = Tree::of(&menu);
    let (id, node) = tree.node("fixture.submenu");
    assert!(node.supports_action(Action::Expand));
    assert!(node.supports_action(Action::Collapse));
    let path = tree.path("fixture.submenu");
    assert!(
        menu.handle_accessibility_request(&path, &request(Action::Expand, id))
            .redraw_popup
    );
    assert_eq!(
        Tree::of(&menu).node("fixture.submenu").1.is_expanded(),
        Some(true)
    );
    assert!(matches!(&queue.drain()[..], [PopupCommand::Open { .. }]));
    assert!(
        menu.handle_accessibility_request(&path, &request(Action::Collapse, id))
            .redraw_popup
    );
    assert_eq!(
        Tree::of(&menu).node("fixture.submenu").1.is_expanded(),
        Some(false)
    );
    assert!(matches!(&queue.drain()[..], [PopupCommand::Close { .. }]));
}

#[test]
fn every_item_is_where_the_menu_places_it_and_scrolled_rows_stay() {
    let queue = PopupCommandQueue::new();

    // Fractional text scales and offsets make rounding differences between
    // ways of placing a row visible.
    for factor in [1.0, 1.37, 2.25] {
        let mut menu = open_menu(
            &queue,
            PopupMenuPopupRequest {
                logical_width: 200.0,
                max_logical_height: Some(120.0),
                ..menu_request(every_kind_entries())
            },
            Appearance::Dark.with_text_scale(TextScale::new(factor).unwrap()),
        );
        let max = menu.max_scroll_offset();
        assert!(max > 0.0, "the fixture scrolls");

        for offset in [0.0, max * 0.37, max] {
            menu.scroll_offset = offset;
            let tree = Tree::of(&menu);
            let bounds = |label| tree.node(label).1.bounds();
            let placed = |rect| Some(rect_to_accesskit(rect));
            let row = |index| menu.item_rect(index, 200.0);

            for (label, index) in [
                ("fixture.header", 0),
                ("fixture.action", 1),
                ("fixture.current", 2),
                ("fixture.disabled", 3),
                ("fixture.submenu", 5),
            ] {
                assert_eq!(
                    bounds(label),
                    placed(row(index)),
                    "{label} at {factor}, {offset}"
                );
            }

            // A toggle's sides end where the pointer finds the other side.
            let [left, right] = toggle_halves(row(6));
            assert_eq!(bounds("fixture.left"), placed(left), "{offset}");
            assert_eq!(bounds("fixture.right"), placed(right), "{offset}");
            let seam = Point::new(right.left, right.center_y());
            assert!(menu.toggle_side_at(6, seam) == Some(MenuToggleSide::Right));
            let before = Point::new(seam.x.next_down(), seam.y);
            assert!(menu.toggle_side_at(6, before) == Some(MenuToggleSide::Left));

            let PopupMenuEntry::ButtonGrid { columns, buttons } = &menu.rows.entries()[7] else {
                panic!("the eighth row is a grid");
            };
            let mut cells = action_grid_button_rects(row(7), *columns, buttons);
            assert_eq!(bounds("fixture.add"), placed(cells.next().unwrap()));
            assert_eq!(bounds("fixture.unavailable"), placed(cells.next().unwrap()));
        }

        // Scrolled to the end, the header is above the visible rows, and
        // assistive technology still found it there.
        assert!(menu.item_rect(0, 200.0).bottom <= menu.rows_viewport(200.0).top);
    }
}

#[test]
fn a_long_menu_announces_its_last_row_where_the_pointer_finds_it() {
    let queue = PopupCommandQueue::new();
    let entries: Vec<_> = (0..1000)
        .map(|id| PopupMenuEntry::action(id, "fixture.action"))
        .chain((0..1000).map(|id| {
            PopupMenuEntry::toggle(
                id,
                "fixture.left",
                id,
                "fixture.right",
                MenuToggleSide::Left,
            )
        }))
        .collect();
    let last = entries.len() - 1;
    let mut menu = open_menu(
        &queue,
        PopupMenuPopupRequest {
            logical_width: 200.0,
            max_logical_height: Some(300.0),
            ..menu_request(entries)
        },
        Appearance::Dark.with_text_scale(TextScale::new(1.37).unwrap()),
    );
    menu.scroll_offset = menu.max_scroll_offset();
    let row = menu.item_rect(last, 200.0);

    // Adding each row's height to a running top from the scrolled padding,
    // as painting and assistive technology once did, accumulates rounding
    // over a long menu until the last row lands visibly elsewhere.
    let walked = menu
        .rows
        .entries()
        .iter()
        .take(last)
        .fold(MENU_PADDING - menu.scroll_offset, |top, entry| {
            top + menu_entry_height(entry, menu.text_scale)
        });
    assert!(
        (walked - row.top).abs() > 1.0,
        "the fixture accumulates a visible error: {walked} and {}",
        row.top
    );

    let tree = Tree::of(&menu);
    let [left, _] = toggle_halves(row);
    let (_, node) = tree
        .nodes
        .iter()
        .find(|(id, _)| tree.paths.get(id).is_some_and(|path| path == &[last, 0]))
        .expect("the last toggle's left side is an item");
    assert_eq!(node.bounds(), Some(rect_to_accesskit(left)));
    assert_eq!(menu.hit_test(left.center()), Some(last));
}
