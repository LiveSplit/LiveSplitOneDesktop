//! A dropdown or suggestion list as assistive technology sees it: a list box
//! of its rows as options.
//!
//! The active row, the one Enter would choose, is the selected option and
//! the focus, at its painted place, scrolled rows included. Choosing an
//! option goes through the same result as clicking its row, and focusing one
//! makes it the active row, scrolled into view, as arrow keys do.

use crate::{
    AccessibilityBuilder,
    accessibility::rect_to_accesskit,
    accesskit::{Action, ActionRequest, Node, NodeId, Role},
    graphics::Rect,
    popup_runtime::{PopupUpdate, dropdown::DropdownPopup},
};

impl DropdownPopup {
    pub(crate) fn accessibility_nodes(&self, builder: &mut AccessibilityBuilder) -> Vec<NodeId> {
        let width = self.request.logical_width as f32;
        let content_width = self.content_width(width);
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
                    node.set_bounds(rect_to_accesskit(self.item_rect_with_metrics(
                        index,
                        content_width,
                        &metrics,
                    )));
                    node.set_selected(self.active_index == Some(index));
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

        let mut list = Node::new(Role::ListBox);
        list.set_bounds(rect_to_accesskit(Rect::from_wh(
            width,
            self.popup_height() as f32,
        )));
        let list = builder.push_node(&[], list, options);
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
