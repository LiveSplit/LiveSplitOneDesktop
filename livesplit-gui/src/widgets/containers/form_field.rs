//! Publishes the visible caption and controls of one form field. Layout and
//! action routing belong to the owner. Child indices must match those used
//! for event dispatch, even when table cells have extra semantic ancestors.

use crate::{
    AccessibilityBuilder,
    accessibility::{is_accessible_rect, rect_to_accesskit},
    graphics::Rect,
    widgets::Widget,
};
use accesskit::{Node, NodeId, Role};

pub(crate) struct FieldNodes {
    pub(crate) labels: Vec<NodeId>,
    pub(crate) values: Vec<NodeId>,
    pub(crate) caption: Option<NodeId>,
}

impl FieldNodes {
    pub(crate) fn collect<M>(
        children: &[Box<dyn Widget<M>>],
        first_index: usize,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
    ) -> Self {
        let mut labels = Vec::new();
        let mut values = Vec::new();
        let Some((label, controls)) = children.split_first() else {
            return Self {
                labels,
                values,
                caption: None,
            };
        };

        path.push(first_index);
        label.append_accessibility(builder, path, &mut labels);
        path.pop();
        let caption = builder.with_field_label(labels.first().copied(), |builder| {
            for (offset, control) in controls.iter().enumerate() {
                path.push(first_index + 1 + offset);
                control.append_accessibility(builder, path, &mut values);
                path.pop();
            }
        });
        Self {
            labels,
            values,
            caption,
        }
    }
}

/// A standalone field, including vertically stacked inputs and file choosers.
/// Only this explicit form boundary groups children of a flex container.
pub(crate) fn append_group<M>(
    children: &[Box<dyn Widget<M>>],
    bounds: Rect,
    builder: &mut AccessibilityBuilder,
    path: &mut Vec<usize>,
    nodes: &mut Vec<NodeId>,
) {
    if !is_accessible_rect(bounds) {
        return;
    }
    let FieldNodes {
        mut labels,
        values,
        caption,
    } = FieldNodes::collect(children, 0, builder, path);
    labels.extend(values);
    if !labels.is_empty() {
        let mut group = Node::new(Role::Group);
        group.set_bounds(rect_to_accesskit(bounds));
        if let Some(caption) = caption {
            group.push_labelled_by(caption);
        }
        nodes.push(builder.push_node(path, group, labels));
    }
}
