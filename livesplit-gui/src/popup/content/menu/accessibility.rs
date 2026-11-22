//! A menu as assistive technology sees it: its rows as menu items, and the
//! actions it performs on them.
//!
//! Every row a user can act on is a node, at its painted place (scrolled
//! rows included, outside the visible part): actions and submenus as menu
//! items, a toggle's two sides and a button grid's buttons as items of their
//! own. Headers are labels; separators are decorative and left out. The
//! keyboard selection is the focus, since that is what Enter acts on;
//! pointer hover is not, so a screen reader's focus does not follow the
//! mouse. Actions go through the same paths as keyboard and pointer input,
//! so a screen reader can do nothing a user could not.

use crate::{
    AccessibilityBuilder,
    accessibility::rect_to_accesskit,
    accesskit::{Action, ActionRequest, HasPopup, Node, NodeId, Role, Toggled},
    graphics::Rect,
    popup::{
        PopupUpdate,
        content::menu::{
            KeyboardSelection, MENU_PADDING, MenuPopup, MenuToggleSide, action_grid_button_rects,
            menu_control_rect, menu_entry_height,
        },
    },
    widgets::{PopupMenuEntry, PopupMenuInitialSelection},
};

impl MenuPopup {
    pub(crate) fn accessibility_nodes(&self, builder: &mut AccessibilityBuilder) -> Vec<NodeId> {
        let width = self.request.logical_width as f32;
        let mut items = Vec::new();
        let mut top = MENU_PADDING - self.scroll_offset;

        for (index, entry) in self.request.entries.iter().enumerate() {
            let height = menu_entry_height(entry);
            let row = Rect::from_xywh(0.0, top, width, height);
            top += height;

            match entry {
                PopupMenuEntry::Action {
                    label,
                    enabled,
                    active,
                    ..
                } => {
                    // A checked row, such as the open file among known ones,
                    // reads as checked; the others are plain items.
                    let mut node = Node::new(if *active {
                        Role::MenuItemCheckBox
                    } else {
                        Role::MenuItem
                    });

                    if *active {
                        node.set_toggled(Toggled::True);
                    }

                    if let Some(help) = entry.tooltip() {
                        node.set_description(help);
                    }
                    items.push(self.push_item(builder, &[index], node, label, row, *enabled));
                }
                PopupMenuEntry::Submenu { label, enabled, .. } => {
                    let mut node = Node::new(Role::MenuItem);
                    node.set_has_popup(HasPopup::Menu);
                    node.set_expanded(self.open_submenu_index == Some(index));
                    if *enabled {
                        node.add_action(Action::Expand);
                        node.add_action(Action::Collapse);
                    }
                    if let Some(help) = entry.tooltip() {
                        node.set_description(help);
                    }
                    items.push(self.push_item(builder, &[index], node, label, row, *enabled));
                }
                PopupMenuEntry::Header { label } => {
                    let mut node = Node::new(Role::Label);
                    node.set_label(label.as_str());
                    node.set_bounds(rect_to_accesskit(row));
                    items.push(builder.push_node(&[index], node, Vec::new()));
                }
                PopupMenuEntry::Toggle {
                    left_label,
                    right_label,
                    selected_right,
                    ..
                } => {
                    let toggle = menu_control_rect(row);
                    let half = toggle.width() * 0.5;

                    for (side, label, rect) in [
                        (
                            MenuToggleSide::Left,
                            left_label,
                            Rect::from_xywh(toggle.left, toggle.top, half, toggle.height()),
                        ),
                        (
                            MenuToggleSide::Right,
                            right_label,
                            Rect::from_xywh(toggle.left + half, toggle.top, half, toggle.height()),
                        ),
                    ] {
                        let mut node = Node::new(Role::MenuItemRadio);
                        let selected = *selected_right == (side == MenuToggleSide::Right);
                        node.set_toggled(if selected {
                            Toggled::True
                        } else {
                            Toggled::False
                        });
                        let path = [index, side_index(side)];
                        items.push(self.push_item(builder, &path, node, label, rect, true));
                    }
                }
                PopupMenuEntry::ButtonGrid { columns, buttons } => {
                    let rects = action_grid_button_rects(row, *columns, buttons);

                    for (button_index, (button, rect)) in buttons.iter().zip(rects).enumerate() {
                        let mut node = Node::new(Role::MenuItem);
                        // Keyboard help belongs to the focused button. A
                        // separate unfocused Tooltip window need not announce
                        // itself for the same caller-supplied help to be read.
                        if let Some(help) = button.tooltip {
                            node.set_description(help);
                        }
                        items.push(self.push_item(
                            builder,
                            &[index, button_index],
                            node,
                            button.label,
                            rect,
                            button.enabled,
                        ));
                    }
                }
                PopupMenuEntry::Separator => {}
            }
        }

        let mut menu = Node::new(Role::Menu);
        menu.set_bounds(rect_to_accesskit(Rect::from_wh(
            width,
            self.popup_height() as f32,
        )));
        let menu = builder.push_node(&[], menu, items);
        // Without a keyboard selection, the menu itself has the focus.
        builder.set_focus(menu);
        vec![menu]
    }

    /// Push an item a user can act on, focused if it is the keyboard
    /// selection at `path`.
    fn push_item(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &[usize],
        mut node: Node,
        label: &str,
        rect: Rect,
        enabled: bool,
    ) -> NodeId {
        node.set_label(label);
        node.set_bounds(rect_to_accesskit(rect));

        if enabled {
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
        } else {
            node.set_disabled();
        }

        let id = builder.push_node(path, node, Vec::new());

        if self
            .keyboard_selection
            .is_some_and(|selection| selects(selection, path))
        {
            builder.set_focus(id);
        }

        id
    }

    pub(crate) fn handle_accessibility_request(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> PopupUpdate {
        let Some(&index) = path.first() else {
            return PopupUpdate::none();
        };
        let side = match path.get(1) {
            Some(0) => Some(MenuToggleSide::Left),
            Some(1) => Some(MenuToggleSide::Right),
            _ => None,
        };

        match (request.action, self.request.entries.get(index)) {
            (Action::Focus, Some(PopupMenuEntry::Toggle { .. })) => {
                let Some(side) = side else {
                    return PopupUpdate::none();
                };
                PopupUpdate::from(
                    self.set_keyboard_selection(Some(KeyboardSelection::Toggle { index, side })),
                )
            }
            (Action::Focus, Some(PopupMenuEntry::ButtonGrid { .. })) => {
                let Some(&button) = path.get(1) else {
                    return PopupUpdate::none();
                };
                PopupUpdate::from(
                    self.set_keyboard_selection(Some(KeyboardSelection::GridButton {
                        index,
                        button,
                    })),
                )
            }
            (Action::Focus, Some(_)) => PopupUpdate::from(
                self.set_keyboard_selection(Some(KeyboardSelection::Entry(index))),
            ),
            (Action::Click, Some(PopupMenuEntry::Toggle { .. })) => {
                side.map_or_else(PopupUpdate::none, |side| self.activate_toggle(index, side))
            }
            (Action::Click, Some(PopupMenuEntry::ButtonGrid { .. })) => {
                path.get(1).map_or_else(PopupUpdate::none, |&button| {
                    self.activate_action_grid_button(index, button)
                })
            }
            (Action::Click | Action::Expand, Some(PopupMenuEntry::Submenu { .. })) => {
                // As Enter does: the submenu opens with its first row
                // selected, ready for the screen reader's next move.
                self.close_tooltip();
                PopupUpdate::from(
                    self.open_submenu(index, PopupMenuInitialSelection::FirstSelectable),
                )
            }
            (Action::Collapse, Some(PopupMenuEntry::Submenu { .. }))
                if self.open_submenu_index == Some(index) =>
            {
                PopupUpdate::from(self.close_child_popup())
            }
            (Action::Click, Some(PopupMenuEntry::Action { id, enabled, .. })) if *enabled => {
                let id = *id;
                self.close_tooltip();
                PopupUpdate::close_hierarchy_with_owner_redraw()
                    .with_result(crate::PopupValue::Menu(id))
            }
            _ => PopupUpdate::none(),
        }
    }
}

/// The path segment of a toggle's side.
fn side_index(side: MenuToggleSide) -> usize {
    match side {
        MenuToggleSide::Left => 0,
        MenuToggleSide::Right => 1,
    }
}

/// Whether `selection` selects the node at `path`.
fn selects(selection: KeyboardSelection, path: &[usize]) -> bool {
    match selection {
        KeyboardSelection::Entry(index) => path == [index],
        KeyboardSelection::Toggle { index, side } => path == [index, side_index(side)],
        KeyboardSelection::GridButton { index, button } => path == [index, button],
    }
}
