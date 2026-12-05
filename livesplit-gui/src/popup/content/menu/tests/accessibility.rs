//! A menu's accessibility tree and the actions assistive technology performs
//! on it, without a window or adapter.

use crate::{
    AccessibilityBuilder, PopupValue,
    accesskit::{Action, ActionRequest, HasPopup, Node, NodeId, Role, Toggled, TreeId},
    graphics::{Rect, icons::PLUS_ICON},
    popup::content::menu::tests::*,
    widgets::PopupMenuButton,
};
use std::collections::HashMap;

/// A menu with one entry of every kind.
fn every_kind(queue: &PopupCommandQueue) -> MenuPopup {
    MenuPopup::new(
        PopupMenuPopupRequest {
            entries: vec![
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
    )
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
    menu.window_id = Some(WindowId::from_raw(44));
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
    assert_eq!(menu.open_submenu_index, Some(5));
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
    menu.window_id = Some(WindowId::from_raw(44));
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
