//! Logical widget accessibility trees and their native publication geometry.
//!
//! Widgets supply logical bounds and stable action paths; native adapters own
//! screen coordinates and actions. Publish through the window's current scale
//! exactly once, after layout, rather than changing individual widget geometry.

use crate::{graphics::Rect, text::boundaries::graphemes};
use accesskit::{
    Action, Affine, HasPopup, Invalid, Live, Node, NodeId, Rect as AccessKitRect, Role, TreeId,
    TreeInfo, TreeUpdate,
};
use std::{collections::HashMap, num::NonZeroUsize};

pub const ROOT_NODE_ID: NodeId = NodeId(0);
pub const DOCUMENT_NODE_ID: NodeId = NodeId(1);

#[derive(Clone, Debug)]
pub struct AccessibilityTreeState {
    tree_update: TreeUpdate,
    node_paths: HashMap<NodeId, Vec<usize>>,
}

impl AccessibilityTreeState {
    pub fn into_parts(self) -> (TreeUpdate, HashMap<NodeId, Vec<usize>>) {
        (self.tree_update, self.node_paths)
    }

    /// Convert one freshly built logical tree to AccessKit's physical pixels.
    /// The caller supplies the native window's current positive, finite scale.
    pub(crate) fn into_physical_parts(
        mut self,
        scale_factor: f64,
    ) -> (TreeUpdate, HashMap<NodeId, Vec<usize>>) {
        if scale_factor != 1.0 {
            // AccessKit applies ancestor transforms to bounds, text geometry and
            // hit testing. Without this conversion Retina targets occupy half
            // their painted extent. One root transform also preserves nested
            // transforms and action identities instead of rewriting every node.
            // Its single boxed value belongs to an already-required native tree
            // publication; inactive accessibility adds no layout/paint allocation.
            let (_, root) = self
                .tree_update
                .nodes
                .first_mut()
                .expect("AccessibilityBuilder always inserts the window root first");
            root.set_transform(Affine::scale(scale_factor));
        }

        self.into_parts()
    }
}

/// An activation target for a custom-painted surface's existing context menu.
/// The caller supplies logical bounds and the localized name, and routes both
/// activation actions to the same keyboard-accessible menu opening.
pub fn context_menu_button(label: &str, bounds: Rect) -> Option<Node> {
    if !is_accessible_rect(bounds) {
        return None;
    }

    let mut button = Node::new(Role::Button);
    button.set_label(label);
    button.set_bounds(rect_to_accesskit(bounds));
    button.set_has_popup(HasPopup::Menu);
    for action in [Action::Focus, Action::Click, Action::ShowContextMenu] {
        button.add_action(action);
    }
    Some(button)
}

/// Use the visible popup lifetime for the state, including dismissal by Escape.
pub(crate) fn set_popup_expansion(node: &mut Node, expanded: bool, enabled: bool) {
    node.set_expanded(expanded);
    if enabled {
        node.add_action(Action::Expand);
        node.add_action(Action::Collapse);
    }
}

/// A navigable control exposes its destination separately from its visible name.
pub(crate) fn action_node(label: &str, url: Option<&str>) -> Node {
    let mut node = if let Some(url) = url {
        let mut link = Node::new(Role::Link);
        link.set_url(url);
        link
    } else {
        Node::new(Role::Button)
    };
    node.set_label(label);
    node
}

/// Static text takes its native name from its value. A heading instead exposes
/// a name and a navigation level, independent of the font used to draw it.
pub(crate) fn text_node(text: &str, heading: Option<NonZeroUsize>) -> Node {
    if let Some(level) = heading {
        let mut node = Node::new(Role::Heading);
        node.set_level(level.get());
        node.set_label(text);
        node
    } else {
        let mut node = Node::new(Role::Label);
        node.set_value(text);
        node
    }
}

/// UTF-8 lengths of the individual characters exposed in an AccessKit text run.
pub(crate) fn text_run_lengths(text: &str) -> impl Iterator<Item = u8> + '_ {
    graphemes(text).flat_map(|grapheme| {
        // AccessKit stores a unit length in one byte. An unusually long combining
        // sequence must fall back to scalar boundaries instead of truncating its
        // length or making arbitrary web text panic during accessibility export.
        let whole = u8::try_from(grapheme.len()).ok();
        let split = if whole.is_none() { grapheme } else { "" };
        whole
            .into_iter()
            .chain(split.chars().map(|character| character.len_utf8() as u8))
    })
}

pub struct AccessibilityBuilder {
    title: String,
    window_bounds: Rect,
    nodes: Vec<(NodeId, Node)>,
    node_paths: HashMap<NodeId, Vec<usize>>,
    focus: Option<NodeId>,
}

impl AccessibilityBuilder {
    pub fn new(title: impl Into<String>, window_bounds: Rect) -> Self {
        Self {
            title: title.into(),
            window_bounds,
            nodes: Vec::new(),
            node_paths: HashMap::new(),
            focus: None,
        }
    }

    pub fn push_node(&mut self, path: &[usize], mut node: Node, children: Vec<NodeId>) -> NodeId {
        let node_id = self.node_id_for_path(path);

        if !children.is_empty() {
            node.set_children(children);
        }

        self.node_paths.insert(node_id, path.to_vec());
        self.nodes.push((node_id, node));
        node_id
    }

    /// Publish a control and the panel it labels. Panel contents keep their
    /// widget paths; the suffix identifies only the structural panel node.
    pub(crate) fn push_control_and_panel(
        &mut self,
        path: &mut Vec<usize>,
        control: Node,
        panel_suffix: usize,
        mut panel: Node,
        children: Vec<NodeId>,
    ) -> (NodeId, NodeId) {
        // Both nodes refer to each other. Link their assigned IDs directly so
        // nested panels need neither a tree scan nor a guess at an unused ID.
        let control_index = self.nodes.len();
        let control_id = self.push_node(path, control, Vec::new());
        panel.push_labelled_by(control_id);
        path.push(panel_suffix);
        let panel_id = self.push_node(path, panel, children);
        path.pop();
        self.nodes[control_index].1.push_controlled(panel_id);
        (control_id, panel_id)
    }

    /// Describe the wrapped widget's primary accessible root. Other roots may
    /// be an inline action or a validation status with its own name and help.
    pub(crate) fn with_tooltip(
        &mut self,
        roots: &mut Vec<NodeId>,
        help: &str,
        publish: impl FnOnce(&mut Self, &mut Vec<NodeId>),
    ) {
        if help.is_empty() {
            publish(self, roots);
            return;
        }
        self.with_primary_node(roots, publish, |node| add_tooltip_description(node, help));
    }

    /// Extend the wrapped control's semantics without changing any sibling
    /// actions or statuses. Only nodes emitted by this call are considered.
    pub fn with_primary_node(
        &mut self,
        roots: &mut Vec<NodeId>,
        publish: impl FnOnce(&mut Self, &mut Vec<NodeId>),
        decorate: impl FnOnce(&mut Node),
    ) {
        let first_root = roots.len();
        let start = self.nodes.len();
        publish(self, roots);
        if let Some(primary) = roots.get(first_root)
            && let Some((_, node)) = self.nodes[start..]
                .iter_mut()
                .rev()
                .find(|(id, _)| id == primary)
        {
            decorate(node);
        }
    }

    /// Associate newly emitted form controls with the preceding visible caption.
    /// A cell may also contain a status or an independently named action such
    /// as Clear. Those keep their own semantics. Existing explicit names equal
    /// to the caption can retain both their direct name and the relationship.
    pub(crate) fn with_field_label(
        &mut self,
        caption: Option<NodeId>,
        publish: impl FnOnce(&mut Self),
    ) -> Option<NodeId> {
        let start = self.nodes.len();
        publish(self);
        let (before, fields) = self.nodes.split_at_mut(start);
        let caption = caption?;
        // The caption is a root of the cell emitted immediately before these
        // controls. Searching backwards visits at most that cell's own nodes.
        let (_, label) = before.iter().rev().find(|(id, _)| *id == caption)?;
        if label.role() != Role::Label {
            return None;
        }
        for (_, field) in fields {
            let is_value_control = match field.role() {
                Role::TextInput
                | Role::MultilineTextInput
                | Role::PasswordInput
                | Role::ComboBox
                | Role::EditableComboBox
                | Role::Switch
                | Role::CheckBox
                | Role::Slider
                | Role::ColorWell => true,
                // Picker and recorder buttons carry the setting's value.
                // Browse, Clear and spin buttons are independently named actions.
                Role::Button => field.value().is_some(),
                _ => false,
            };
            if is_value_control
                && field.labelled_by().is_empty()
                && field.label().is_none_or(|name| Some(name) == label.value())
            {
                field.push_labelled_by(caption);
                // The caption owns the visual tooltip. Expose its help on the
                // associated value too, where keyboard focus actually lands.
                if let Some(help) = label.description() {
                    add_tooltip_description(field, help);
                }
            }
        }
        Some(caption)
    }

    /// Publish an editable field and, while its draft is invalid, a related
    /// status. The description can be queried on the field even on adapters
    /// without an invalid-state property. A separate live node announces the
    /// reason once on appearance or change, independently of further typing.
    pub(crate) fn push_text_input(
        &mut self,
        path: &mut Vec<usize>,
        mut field: Node,
        error: Option<&str>,
        siblings: &mut Vec<NodeId>,
    ) -> NodeId {
        // Field subcontrols use small indices for actions. Reserve a distinct
        // suffix for the noninteractive error, stable until the draft is valid.
        const ERROR_PATH: usize = usize::MAX;
        let error_id = error.map(|reason| {
            let mut status = Node::new(Role::Status);
            status.set_label(reason);
            status.set_live(Live::Polite);
            path.push(ERROR_PATH);
            let id = self.push_node(path, status, Vec::new());
            path.pop();

            field.set_invalid(Invalid::True);
            field.set_description(reason);
            field.set_error_message(id);
            id
        });

        let field_id = self.push_node(path, field, Vec::new());
        siblings.push(field_id);
        siblings.extend(error_id);
        field_id
    }

    /// Publish a single-selection control whose keyboard focus follows its
    /// selected item. The caller supplies its native roles and measured bounds.
    pub(crate) fn push_choices<'a>(
        &mut self,
        path: &mut Vec<usize>,
        mut group: Node,
        item_role: Role,
        choices: impl ExactSizeIterator<Item = (&'a str, Rect)>,
        selected: Option<usize>,
        focused: bool,
    ) -> NodeId {
        let mut children = Vec::with_capacity(choices.len());
        for (index, (label, rect)) in choices.enumerate() {
            let mut item = Node::new(item_role);
            item.set_label(label);
            item.set_selected(Some(index) == selected);
            item.set_bounds(rect_to_accesskit(rect));
            item.add_action(Action::Click);
            item.add_action(Action::Focus);
            path.push(index);
            let id = self.push_node(path, item, Vec::new());
            path.pop();
            if focused && Some(index) == selected {
                self.set_focus(id);
            }
            children.push(id);
        }
        if focused && selected.is_none() {
            group.add_action(Action::Focus);
        }
        let id = self.push_node(path, group, children);
        if focused && selected.is_none() {
            self.set_focus(id);
        }
        id
    }

    /// Publish one tab list and its shared active panel. Only the selected
    /// tab controls the panel. A tab list with no selection leaves any
    /// independently accessible content in its normal reading order.
    pub(crate) fn append_tab_panel(
        &mut self,
        path: &mut Vec<usize>,
        roots: &mut Vec<NodeId>,
        bounds: Rect,
        tabs: impl FnOnce(&mut Self, &mut Vec<usize>, &mut Vec<NodeId>),
        content: impl FnOnce(&mut Self, &mut Vec<usize>, &mut Vec<NodeId>),
    ) {
        let start = self.nodes.len();
        tabs(self, path, roots);
        // Only inspect the tab strip just emitted. The panel can itself
        // contain tabs, and a large splits table must not be scanned here.
        let selected = self.nodes[start..]
            .iter()
            .position(|(_, n)| n.role() == Role::Tab && n.is_selected() == Some(true));
        let Some(index) = selected.map(|offset| start + offset) else {
            content(self, path, roots);
            return;
        };

        let mut children = Vec::new();
        content(self, path, &mut children);
        let mut panel = Node::new(Role::TabPanel);
        panel.set_bounds(rect_to_accesskit(bounds));
        panel.push_labelled_by(self.nodes[index].0);
        let id = self.push_node(path, panel, children);
        self.nodes[index].1.push_controlled(id);
        roots.push(id);
    }

    pub fn set_focus(&mut self, node_id: NodeId) {
        if self.focus.is_none() {
            self.focus = Some(node_id);
        }
    }

    pub fn finish(mut self, children: Vec<NodeId>) -> AccessibilityTreeState {
        let mut document = Node::new(Role::Document);

        if is_accessible_rect(self.window_bounds) {
            document.set_bounds(rect_to_accesskit(self.window_bounds));
        }

        document.set_children(children);

        let mut root = Node::new(Role::Window);

        if !self.title.is_empty() {
            root.set_label(self.title.as_str());
        }

        if is_accessible_rect(self.window_bounds) {
            root.set_bounds(rect_to_accesskit(self.window_bounds));
        }

        root.set_children(vec![DOCUMENT_NODE_ID]);
        self.nodes.insert(0, (DOCUMENT_NODE_ID, document));
        self.nodes.insert(0, (ROOT_NODE_ID, root));

        AccessibilityTreeState {
            tree_update: TreeUpdate {
                nodes: self.nodes,
                tree: Some(TreeInfo::new(ROOT_NODE_ID)),
                tree_id: TreeId::ROOT,
                focus: self.focus.unwrap_or(DOCUMENT_NODE_ID),
            },
            node_paths: self.node_paths,
        }
    }

    fn node_id_for_path(&self, path: &[usize]) -> NodeId {
        let mut hash = 0xcbf29ce484222325u64;

        for &segment in path {
            hash ^= (segment as u64).wrapping_add(1);
            hash = hash.wrapping_mul(0x100000001b3);
        }

        let mut candidate = hash.max(2);

        while self.node_paths.contains_key(&NodeId(candidate)) {
            candidate = candidate.wrapping_add(1).max(2);
        }

        NodeId(candidate)
    }
}

/// Add authored help to the existing accessible control. Clipped captions
/// and icon names already reach readers in full. A validation correction
/// takes priority until the draft is valid again.
pub(crate) fn add_tooltip_description(node: &mut Node, help: &str) {
    if help.trim().is_empty()
        || node.label() == Some(help)
        || (node.role() == Role::Label && node.value() == Some(help))
        || node.error_message().is_some()
    {
        return;
    }

    match node.description() {
        Some(existing) if existing == help => {}
        Some(existing) if !existing.is_empty() => {
            // An option hint or instructions specific to this control can
            // coexist with the setting's explanation. Allocate the combined
            // text only when publishing an accessible node with both.
            node.set_description(format!("{existing}\n\n{help}"));
        }
        _ => node.set_description(help),
    }
}

pub fn rect_to_accesskit(rect: Rect) -> AccessKitRect {
    AccessKitRect {
        x0: rect.left as f64,
        y0: rect.top as f64,
        x1: rect.right as f64,
        y1: rect.bottom as f64,
    }
}

pub fn is_accessible_rect(rect: Rect) -> bool {
    rect.width() > 0.0 && rect.height() > 0.0
}

#[cfg(test)]
mod tests {
    use crate::{
        accessibility::{AccessibilityBuilder, ROOT_NODE_ID, rect_to_accesskit},
        graphics::Rect,
    };
    use accesskit::{Affine, Node, Role};

    #[test]
    fn field_help_follows_the_input_without_displacing_its_validation_error() {
        let build = |error| {
            let mut builder = AccessibilityBuilder::new("fixture", Rect::new_empty());
            let mut roots = Vec::new();
            let mut path = vec![0];
            builder.with_tooltip(&mut roots, "fixture.help", |builder, roots| {
                builder.push_text_input(&mut path, Node::new(Role::TextInput), error, roots);
                // A text field can also publish an independently named trailing button.
                roots.push(builder.push_node(&[0, 0], Node::new(Role::Button), Vec::new()));
            });
            builder.finish(roots).into_parts().0
        };
        for error in [None, Some("fixture.correction"), None] {
            let tree = build(error);
            let (_, input) = tree
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::TextInput)
                .unwrap();
            assert_eq!(input.description(), error.or(Some("fixture.help")));
            for (_, node) in tree
                .nodes
                .iter()
                .filter(|(_, n)| matches!(n.role(), Role::Status | Role::Button))
            {
                assert_eq!(node.description(), None);
            }
        }
    }

    #[test]
    fn native_publication_scales_geometry_without_changing_focus_or_action_paths() {
        // Include fractional desktop scaling and Retina, as the coordinate
        // contract is shared by every native adapter rather than an OS policy.
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            let window_bounds = Rect::from_xywh(0.0, 0.0, 520.0, 540.0);
            let control_bounds = rect_to_accesskit(Rect::from_xywh(260.0, 102.0, 220.0, 30.0));
            let local_transform = Affine::translate((4.0, 6.0));
            let mut builder = AccessibilityBuilder::new("fixture.window", window_bounds);
            let mut control = Node::new(Role::ComboBox);
            control.set_bounds(control_bounds);
            control.set_transform(local_transform);
            let target = builder.push_node(&[2, 1], control, Vec::new());
            builder.set_focus(target);
            let logical = builder.finish(vec![target]);
            let (logical_tree, logical_paths) = logical.clone().into_parts();
            let (native_tree, native_paths) = logical.into_physical_parts(scale);

            assert_eq!(native_tree.nodes[0].0, ROOT_NODE_ID);
            assert_eq!(native_tree.focus, target);
            assert_eq!(native_paths, logical_paths);
            assert_eq!(native_tree.nodes[1..], logical_tree.nodes[1..]);

            let root_transform = native_tree.nodes[0]
                .1
                .transform()
                .copied()
                .unwrap_or(Affine::IDENTITY);
            assert_eq!(root_transform, Affine::scale(scale));
            assert_eq!(
                (root_transform * local_transform).transform_rect_bbox(control_bounds),
                Affine::scale(scale)
                    .transform_rect_bbox(local_transform.transform_rect_bbox(control_bounds))
            );

            if scale == 1.0 {
                assert!(native_tree.nodes[0].1.transform().is_none());
            }
        }
    }
}
