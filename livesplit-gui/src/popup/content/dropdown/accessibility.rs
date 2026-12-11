//! A dropdown or suggestion list as assistive technology sees it: a list box
//! of its rows as options.
//!
//! Focus follows browsing. Selection describes the owner's committed value.
//! Suggestions are draft replacements and have no committed list selection.
//! Keeping these distinct lets a native selection request accept the focused
//! option. Choosing an option follows the same result path as clicking it.

use crate::{
    AccessibilityBuilder,
    accessibility::rect_to_accesskit,
    accesskit::{Action, ActionRequest, Node, NodeId, Role},
    graphics::Rect,
    popup::{
        PopupUpdate,
        content::dropdown::{DropdownPopup, Purpose},
    },
};

impl DropdownPopup {
    pub(crate) fn accessibility_nodes(&self, builder: &mut AccessibilityBuilder) -> Vec<NodeId> {
        let width = self.request.anchor.rect.width();
        let options = {
            let metrics = self.metrics();
            self.request
                .items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let mut node = Node::new(Role::ListBoxOption);
                    node.set_label(item.as_str());
                    if let Some(hint) = self.request.hints.get(index) {
                        node.set_description(hint);
                    }
                    node.set_bounds(rect_to_accesskit(
                        self.item_rect_with_metrics(index, width, &metrics),
                    ));
                    node.set_selected(
                        matches!(self.purpose, Purpose::Selection)
                            && self.request.selected == Some(index),
                    );
                    node.add_action(Action::Click);
                    node.add_action(Action::Focus);
                    let id = builder.push_node(&[index], node, Vec::new());

                    if self.active_index == Some(index) {
                        builder.set_focus(id);
                    }

                    id
                })
                .collect()
        };

        let viewport = Rect::from_wh(width, self.popup_height() as f32);
        let mut list = Node::new(Role::ListBox);
        list.set_bounds(rect_to_accesskit(viewport));
        let list = builder.push_node(&[], list, options);
        builder.clip_children(list, viewport);
        builder.set_focus(list);
        vec![list]
    }

    pub(crate) fn handle_accessibility_request(
        &mut self,
        path: &[usize],
        request: &ActionRequest,
    ) -> PopupUpdate {
        let Some(&index) = path
            .first()
            .filter(|&&index| index < self.request.items.len())
        else {
            return PopupUpdate::none();
        };

        match request.action {
            Action::Click => {
                PopupUpdate::close_with_owner_redraw().with_result(self.purpose.result(index))
            }
            Action::Focus => {
                let offset = self.scroll_offset;
                let changed = self.active_index != Some(index);
                self.active_index = Some(index);
                self.hovered_index = None;
                self.scroll_to_item(index);
                PopupUpdate::from(changed || (self.scroll_offset - offset).abs() > f32::EPSILON)
            }
            _ => PopupUpdate::none(),
        }
    }
}
