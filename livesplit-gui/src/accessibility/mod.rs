//! Logical widget accessibility trees and their native publication geometry.
//!
//! Widgets supply logical bounds and stable action paths; native adapters own
//! screen coordinates and actions. Publish through the window's current scale
//! exactly once, after layout, rather than changing individual widget geometry.

pub(crate) mod document_breaks;
pub(crate) mod geometry;

pub use geometry::{is_accessible_rect, rect_to_accesskit};

use crate::{
    graphics::{Color, Point, Rect},
    text::accessible,
};
use accesskit::{
    Action, Affine, HasPopup, Invalid, Live, Node, NodeId, Rect as AccessKitRect, Role, TreeId,
    TreeInfo, TreeUpdate,
};
use std::{collections::HashMap, num::NonZeroUsize, ops::Range};

pub const ROOT_NODE_ID: NodeId = NodeId(0);
pub const DOCUMENT_NODE_ID: NodeId = NodeId(1);

/// Provisional text from the same publication as the field document. UTF-16
/// offsets match both TSF and UI Automation. A private field never seeds this.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Composition {
    pub(crate) field: NodeId,
    pub(crate) range: Range<usize>,
    pub(crate) text: String,
}

/// Data accompanying one complete native tree. Viewports use logical window
/// coordinates and can clip a subtree or just its children. Keeping them
/// separate from AccessKit's filtering flags preserves scrollable targets.
#[derive(Clone, Debug, Default)]
pub(crate) struct NativeSemantics {
    pub(crate) composition: Option<Composition>,
    pub(crate) viewports: geometry::Viewports,
}

/// Select the text a native accessibility protocol can describe. A UIA
/// document represents embedded controls and its TextEdit pattern can report
/// provisional text separately from the committed value.
#[derive(Clone, Copy, Default)]
pub(crate) struct DocumentOptions {
    /// Whether masked fields expose their displayed circles as a text document.
    pub(crate) masked_text: bool,
    pub(crate) embedded_controls: bool,
    pub(crate) marked_text: bool,
}

#[derive(Clone, Debug)]
pub struct AccessibilityTreeState {
    embedded_bounds: Option<HashMap<NodeId, AccessKitRect>>,
    native: NativeSemantics,
    tree_update: TreeUpdate,
    node_paths: HashMap<NodeId, Vec<usize>>,
}

impl AccessibilityTreeState {
    /// Attach localized window-level information without creating a tab stop or
    /// changing the currently focused descendant.
    pub fn with_window_description(mut self, description: &str) -> Self {
        self.window_root().set_description(description);
        self
    }

    fn window_root(&mut self) -> &mut Node {
        &mut self
            .tree_update
            .nodes
            .first_mut()
            .expect("AccessibilityBuilder always inserts the window root first")
            .1
    }

    pub fn into_parts(self) -> (TreeUpdate, HashMap<NodeId, Vec<usize>>) {
        (self.tree_update, self.node_paths)
    }

    /// Convert one freshly built logical tree to AccessKit's physical pixels.
    /// The caller supplies the native window's current positive, finite scale.
    pub(crate) fn into_physical_parts(
        mut self,
        scale_factor: f64,
    ) -> (TreeUpdate, HashMap<NodeId, Vec<usize>>, NativeSemantics) {
        if let Some(bounds) = self.embedded_bounds.take() {
            document_breaks::publish(&mut self.tree_update, bounds);
        }
        if scale_factor != 1.0 {
            // AccessKit applies ancestor transforms to bounds, text geometry and
            // hit testing. Without this conversion Retina targets occupy half
            // their painted extent. One root transform also preserves nested
            // transforms and action identities instead of rewriting every node.
            // Its single boxed value belongs to an already-required native tree
            // publication; inactive accessibility adds no layout/paint allocation.
            self.window_root()
                .set_transform(Affine::scale(scale_factor));
        }

        (self.tree_update, self.node_paths, self.native)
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

/// A field can supply a readable document and a provisional span. The builder
/// assigns the final control ID after registering its children.
pub(crate) trait FieldSource {
    fn append(
        self,
        builder: &mut AccessibilityBuilder,
        path: &mut Vec<usize>,
        field: &mut Node,
    ) -> Option<(Range<usize>, String)>;
}

/// Previous inline box of the same shaped paragraph. Carry this across semantic
/// children (for example text, link, text) so line navigation follows the paint.
#[derive(Default)]
pub(crate) struct RunLine(Option<(usize, usize, NodeId)>);

pub struct AccessibilityBuilder {
    pub(crate) native: NativeSemantics,
    pub(crate) masked_text: bool,
    pub(crate) marked_text: bool,
    embedded_bounds: Option<HashMap<NodeId, AccessKitRect>>,
    field_runs: Vec<NodeId>,
    text_background: Option<Color>,
    text_clip: Rect,
    compositions: Vec<Composition>,
    title: String,
    window_bounds: Rect,
    nodes: Vec<(NodeId, Node)>,
    node_paths: HashMap<NodeId, Vec<usize>>,
    focus: Option<NodeId>,
}

impl AccessibilityBuilder {
    pub(crate) fn with_document_options(
        title: impl Into<String>,
        window_bounds: Rect,
        options: DocumentOptions,
    ) -> Self {
        Self {
            native: NativeSemantics::default(),
            marked_text: options.marked_text,
            masked_text: options.masked_text,
            embedded_bounds: options.embedded_controls.then(HashMap::new),
            field_runs: Vec::new(),
            text_background: None,
            text_clip: window_bounds,
            compositions: Vec::new(),
            title: title.into(),
            window_bounds,
            nodes: Vec::new(),
            node_paths: HashMap::new(),
            focus: None,
        }
    }

    pub fn push_node(&mut self, path: &[usize], mut node: Node, children: Vec<NodeId>) -> NodeId {
        if node.background_color().is_none()
            && let Some(fill) = self.text_background
        {
            node.set_background_color(accessible::color(fill));
        }
        let node_id = self.node_id_for_path(path);

        if !children.is_empty() {
            node.set_children(children);
        }

        self.node_paths.insert(node_id, path.to_vec());
        self.nodes.push((node_id, node));
        node_id
    }

    /// A painted atomic control can occupy one character in the native form
    /// document. Capture its window-local layout bounds while the viewport is
    /// known. Virtual interaction targets and decorative icons use push_node,
    /// since their hit areas need not correspond to anything a reader sees.
    pub(crate) fn push_atomic_control(&mut self, path: &[usize], node: Node) -> NodeId {
        let bounds = node.bounds();
        let id = self.push_node(path, node, Vec::new());
        if let (Some(embedded), Some(bounds)) = (&mut self.embedded_bounds, bounds) {
            embedded.insert(id, bounds.intersect(rect_to_accesskit(self.text_clip)));
        }
        id
    }

    /// Carry the painted surface through transparent containers. In particular,
    /// the scrollbar viewport can clip half a word while every byte remains
    /// available to an assistive reader.
    pub(crate) fn with_text_surface<R>(
        &mut self,
        fill: Option<Color>,
        clip: Rect,
        publish: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let old_fill = self.text_background;
        let old_clip = self.text_clip;
        if let Some(fill) = fill.filter(|c| c.a() != 0) {
            self.text_background = Some(fill);
        }
        if !self.text_clip.intersect(clip) {
            self.text_clip = Rect::new_empty();
        }
        let result = publish(self);
        self.text_clip = old_clip;
        self.text_background = old_fill;
        result
    }

    /// Attach the painted caption to its semantic owner. Use widget-local
    /// clipping here and the enclosing viewport clip in `push_inline_run`.
    pub(crate) fn push_caption(
        &mut self,
        path: &mut Vec<usize>,
        runs: &[accessible::Run],
        origin: Point,
        clip: Rect,
    ) -> Vec<NodeId> {
        let mut line = RunLine::default();
        runs.iter()
            .enumerate()
            .map(|(i, run)| {
                let mut node = run.placed(origin);
                accessible::clip_run(&mut node, rect_to_accesskit(clip));
                path.push(i);
                let id = self.push_inline_run(path, node, run.line, &mut line);
                path.pop();
                id
            })
            .collect()
    }

    pub(crate) fn push_inline_run(
        &mut self,
        path: &[usize],
        mut node: Node,
        line: usize,
        previous: &mut RunLine,
    ) -> NodeId {
        accessible::clip_run(&mut node, rect_to_accesskit(self.text_clip));
        let neighbor = previous
            .0
            .filter(|(_, preceding_line, _)| *preceding_line == line);
        if let Some((_, _, id)) = neighbor {
            node.set_previous_on_line(id);
        }
        let index = self.nodes.len();
        let id = self.push_node(path, node, Vec::new());
        if let Some((index, _, _)) = neighbor {
            self.nodes[index].1.set_next_on_line(id);
        }
        previous.0 = Some((index, line, id));
        id
    }

    pub(crate) fn separator_after(&self, value: &str, line: &RunLine) -> Node {
        let previous = line.0.map(|(index, _, _)| &self.nodes[index].1);
        document_breaks::separator(value, previous)
    }

    /// Publish text runs in logical reading order under a dedicated field path.
    /// Runs on the same visual line link across direction and attribute changes.
    #[cfg(not(native_text))]
    pub(crate) fn push_text_runs(
        &mut self,
        path: &mut Vec<usize>,
        runs: impl ExactSizeIterator<Item = (Node, usize)>,
    ) -> Vec<NodeId> {
        let mut ids = Vec::with_capacity(runs.len());
        let mut previous: Option<(usize, usize, NodeId)> = None;
        for (ordinal, (mut node, line)) in runs.enumerate() {
            let neighbor = previous.filter(|(_, preceding_line, _)| *preceding_line == line);
            if let Some((_, _, id)) = neighbor {
                node.set_previous_on_line(id);
            }
            path.push(ordinal);
            let index = self.nodes.len();
            let id = self.node_id_for_path(path);
            // Ranges reference these IDs as endpoints, but their actions always
            // target the owning field. Reserve the IDs against collisions during
            // construction without copying a widget path that cannot be routed.
            self.node_paths.insert(id, Vec::new());
            self.nodes.push((id, node));
            path.pop();
            if let Some((index, _, _)) = neighbor {
                self.nodes[index].1.set_next_on_line(id);
            }
            previous = Some((index, line, id));
            ids.push(id);
        }
        self.field_runs.extend_from_slice(&ids);
        ids
    }

    /// Expose a composite control's painted caption to text-range clients.
    /// The control already owns its name, role and actions. Transparent
    /// ancestors retain inherited typography without introducing a second
    /// announcement or focus target for the decorative widget.
    pub(crate) fn decorative_caption(
        &mut self,
        publish: impl FnOnce(&mut Self, &mut Vec<NodeId>),
    ) -> Vec<NodeId> {
        let start = self.nodes.len();
        let focus = self.focus;
        let mut roots = Vec::new();
        publish(self, &mut roots);
        self.focus = focus;
        for (id, node) in &mut self.nodes[start..] {
            if let Some(embedded) = &mut self.embedded_bounds {
                embedded.remove(id);
            }
            if node.role() != Role::TextRun {
                node.set_role(Role::GenericContainer);
                node.clear_actions();
                node.clear_child_actions();
                node.clear_label();
                node.clear_value();
                node.clear_description();
            }
        }
        roots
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
        editor: impl FieldSource,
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

        let mark = editor.append(self, path, &mut field);
        let field_id = self.push_node(path, field, Vec::new());
        if let Some((range, text)) = mark {
            self.compositions.push(Composition {
                field: field_id,
                range,
                text,
            });
        }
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

        // Editing or rewrapping can replace every run while the field keeps
        // exactly the same widget action routes.
        for id in self.field_runs {
            self.node_paths.remove(&id);
        }
        self.native.composition = self
            .compositions
            .into_iter()
            .find(|mark| Some(mark.field) == self.focus);
        AccessibilityTreeState {
            embedded_bounds: self.embedded_bounds,
            native: self.native,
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

#[cfg(test)]
mod tests {
    use crate::{
        accessibility::{
            AccessibilityBuilder, DocumentOptions, FieldSource, ROOT_NODE_ID, rect_to_accesskit,
        },
        graphics::Rect,
        text::editor::{
            TextInput,
            accessibility::{EditableField, EditorDocument},
        },
    };
    use accesskit::{Affine, Node, Role};

    #[test]
    fn embedded_objects_and_synthetic_breaks_follow_the_window_document_policy() {
        let bounds = Rect::from_wh(100.0, 40.0);
        for embedded_controls in [false, true] {
            let mut builder = AccessibilityBuilder::with_document_options(
                "",
                bounds,
                DocumentOptions {
                    embedded_controls,
                    ..Default::default()
                },
            );
            let ids = (0..2)
                .map(|i| {
                    let mut control = Node::new(Role::Button);
                    control.set_bounds(rect_to_accesskit(bounds));
                    builder.push_atomic_control(&[i], control)
                })
                .collect();
            let (tree, _, _) = builder.finish(ids).into_physical_parts(1.0);
            let mut runs: Vec<_> = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == Role::TextRun)
                .map(|(_, n)| n.value().unwrap())
                .collect();
            runs.sort_unstable();
            if embedded_controls {
                assert_eq!(runs, ["\n", "\u{fffc}", "\u{fffc}"]);
            } else {
                assert!(runs.is_empty());
            }
        }
    }

    #[test]
    fn only_the_focused_fields_mark_is_published() {
        struct Mark(&'static str);
        impl FieldSource for Mark {
            fn append(
                self,
                _: &mut AccessibilityBuilder,
                _: &mut Vec<usize>,
                _: &mut Node,
            ) -> Option<(std::ops::Range<usize>, String)> {
                Some((0..self.0.len(), self.0.into()))
            }
        }
        let mut builder = AccessibilityBuilder::new("", Rect::new_empty());
        let mut children = Vec::new();
        let first = builder.push_text_input(
            &mut vec![0],
            Node::new(Role::TextInput),
            Mark("a"),
            None,
            &mut children,
        );
        builder.set_focus(first);
        builder.push_text_input(
            &mut vec![1],
            Node::new(Role::TextInput),
            Mark("b"),
            None,
            &mut children,
        );
        let (_, _, mark) = builder.finish(children).into_physical_parts(1.0);
        let mark = mark.composition.unwrap();
        assert_eq!(mark.field, first);
        assert_eq!(mark.text, "a");
    }

    #[test]
    fn field_help_follows_the_input_without_displacing_its_validation_error() {
        let build = |error| {
            let mut builder = AccessibilityBuilder::new("fixture", Rect::new_empty());
            let mut roots = Vec::new();
            let mut path = vec![0];
            builder.with_tooltip(&mut roots, "fixture.help", |builder, roots| {
                builder.push_text_input(
                    &mut path,
                    Node::new(Role::TextInput),
                    EditableField {
                        input: &TextInput::new(String::new(), false),
                        document: &EditorDocument::default(),
                        layout: None,
                        viewport: None,
                    },
                    error,
                    roots,
                );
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
            let (native_tree, native_paths, _) = logical.into_physical_parts(scale);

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
