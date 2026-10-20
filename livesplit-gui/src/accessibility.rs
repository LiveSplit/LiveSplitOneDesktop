use accesskit::TreeId;
use std::collections::HashMap;

use accesskit::{Node, NodeId, Rect as AccessKitRect, Role, TreeInfo, TreeUpdate};
use skia_safe::Rect;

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
