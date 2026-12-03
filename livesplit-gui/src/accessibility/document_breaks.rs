//! Text-stream boundaries and embedded controls in a published native document.
//! The logical widget/action tree stays intact. A separator is an anonymous
//! text run between siblings, outside both of their local document ranges.
//! Editable and selectable documents own their text and selection endpoints.
use accesskit::{Action, Node, NodeId, Rect, Role, TextDirection, TreeUpdate};
use std::collections::HashMap;

pub(crate) const OBJECT_REPLACEMENT: &str = "\u{fffc}";

pub(crate) fn separator(value: &str, previous: Option<&Node>) -> Node {
    let len = value.len();
    let mut node = Node::new(Role::TextRun);
    node.set_value(value);
    node.set_character_lengths(vec![1; len]);
    if value == "\n" {
        node.set_is_line_breaking_object();
    }
    let direction = previous
        .and_then(Node::text_direction)
        .unwrap_or(TextDirection::LeftToRight);
    node.set_text_direction(direction);
    node.set_character_positions(vec![0.0; len]);
    node.set_character_widths(vec![0.0; len]);
    // A structural separator is outside both local text providers. Keep its
    // caret at the trailing edge of the preceding run without a cross-provider
    // next-on-line link that could let a field's range escape its document.
    if let Some(bounds) = previous.and_then(Node::bounds) {
        let x = if direction == TextDirection::RightToLeft {
            bounds.x0
        } else {
            bounds.x1
        };
        node.set_bounds(accesskit::Rect::new(x, bounds.y0, x, bounds.y1));
    } else {
        node.set_bounds(accesskit::Rect::ZERO);
    }
    node
}

#[derive(Clone, Copy)]
struct Edges {
    last_run: usize,
    starts_with_space: bool,
    ends_with_space: bool,
}

struct Break {
    parent: usize,
    before: usize,
    child: NodeId,
    preceding: usize,
}

fn visit(
    index: usize,
    tree: &TreeUpdate,
    indices: &HashMap<NodeId, usize>,
    breaks: &mut Vec<Break>,
    allow_breaks: bool,
) -> Option<Edges> {
    let node = &tree.nodes[index].1;
    if node.role() == Role::TextRun {
        let text = node.value().filter(|s| !s.is_empty())?;
        return Some(Edges {
            last_run: index,
            starts_with_space: text.starts_with(char::is_whitespace),
            ends_with_space: text.ends_with(char::is_whitespace),
        });
    }
    let structural = matches!(
        node.role(),
        Role::Document
            | Role::Group
            | Role::Form
            | Role::Pane
            | Role::Region
            | Role::Section
            | Role::TabPanel
            | Role::GenericContainer
            | Role::Dialog
            | Role::Main
            | Role::Table
            | Role::Grid
            | Role::Row
            | Role::Cell
            | Role::GridCell
            | Role::List
            | Role::ListItem
    );
    let separate = allow_breaks && structural && !node.supports_action(Action::SetTextSelection);
    let mut span: Option<Edges> = None;
    for (before, child) in node.children().iter().enumerate() {
        let Some(&next) = indices.get(child) else {
            continue;
        };
        let Some(edges) = visit(
            next,
            tree,
            indices,
            breaks,
            separate || node.role() == Role::Window,
        ) else {
            continue;
        };
        if let Some(span) = &mut span {
            if separate && !span.ends_with_space && !edges.starts_with_space {
                breaks.push(Break {
                    parent: index,
                    before,
                    child: *child,
                    preceding: span.last_run,
                });
            }
            span.ends_with_space = edges.ends_with_space;
            span.last_run = edges.last_run;
        } else {
            span = Some(edges);
        }
    }
    span
}

/// Reserve an anonymous run in the same ID space as the published nodes.
fn insert_run(
    tree: &mut TreeUpdate,
    indices: &mut HashMap<NodeId, usize>,
    seed: NodeId,
    node: Node,
) -> NodeId {
    let mut id = seed;
    while indices.contains_key(&id) {
        id.0 = id.0.wrapping_add(1);
    }
    indices.insert(id, tree.nodes.len());
    tree.nodes.push((id, node));
    id
}

/// UIA uses U+FFFC for an object with no text, so a dropdown or switch has
/// a position between the labels before and after it. Its one character covers
/// the visible part of the control. Its name, value and actions stay on the
/// owning element. Never change the offsets of an editor or selectable document.
fn insert_objects(
    tree: &mut TreeUpdate,
    indices: &mut HashMap<NodeId, usize>,
    root: NodeId,
    mut candidates: HashMap<NodeId, Rect>,
) {
    if candidates.is_empty() {
        return;
    }
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        let Some(&index) = indices.get(&id) else {
            continue;
        };
        let node = &tree.nodes[index].1;
        // Inline prose already owns the visual line links between its text
        // boxes. An unlinked form placeholder there would create a second,
        // overlapping line. Selection owners likewise define their own offsets.
        if node.supports_action(Action::SetTextSelection)
            || matches!(node.role(), Role::Paragraph | Role::Label | Role::Heading)
        {
            continue;
        }
        if !node.children().is_empty() {
            pending.extend_from_slice(node.children());
            continue;
        }
        let Some(rect) = candidates.remove(&id) else {
            continue;
        };
        let mut run = Node::new(Role::TextRun);
        run.set_value(OBJECT_REPLACEMENT);
        run.set_character_lengths([OBJECT_REPLACEMENT.len() as u8]);
        run.set_word_starts([0]);
        run.set_character_positions([0.0]);
        run.set_character_widths([rect.width() as f32]);
        run.set_text_direction(TextDirection::LeftToRight);
        run.set_bounds(rect);
        // Use a different seed than the paragraph break before the same owner.
        let child = insert_run(tree, indices, NodeId(id.0.rotate_left(1)), run);
        tree.nodes[index].1.push_child(child);
    }
}

pub(crate) fn publish(tree: &mut TreeUpdate, bounds: HashMap<NodeId, Rect>) {
    let Some(root) = tree.tree.as_ref().map(|tree| tree.root) else {
        return;
    };
    let mut indices: HashMap<_, _> = tree
        .nodes
        .iter()
        .enumerate()
        .map(|(i, (id, _))| (*id, i))
        .collect();
    insert_objects(tree, &mut indices, root, bounds);
    let mut breaks = Vec::new();
    visit(indices[&root], tree, &indices, &mut breaks, true);
    // Materialize each affected child list once. IDs derive from the following
    // sibling so inserting an earlier block preserves retained text positions.
    breaks.sort_unstable_by_key(|b| (b.parent, b.before));
    for group in breaks.chunk_by(|a, b| a.parent == b.parent) {
        let parent = group[0].parent;
        let old = tree.nodes[parent].1.children().to_vec();
        let mut children = Vec::with_capacity(old.len() + group.len());
        let mut start = 0;
        for b in group {
            children.extend_from_slice(&old[start..b.before]);
            let node = separator("\n", Some(&tree.nodes[b.preceding].1));
            let id = insert_run(tree, &mut indices, NodeId(!b.child.0), node);
            children.push(id);
            start = b.before;
        }
        children.extend_from_slice(&old[start..]);
        tree.nodes[parent].1.set_children(children);
    }
}
