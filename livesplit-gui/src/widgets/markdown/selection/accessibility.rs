//! Read-only document semantics and selectable text-run positions.
//! Accessible indices count grapheme units, never UTF-8/UTF-16 offsets. Text-run
//! IDs are published explicitly with block geometry, and stale IDs are rejected.

use crate::{
    AccessibilityBuilder,
    accessibility::rect_to_accesskit,
    markdown::selection::{Position, Selection},
    widgets::{
        Column, Update, Widget,
        markdown::selection::{BlockSelection, State},
    },
};
use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId, Role, TextPosition, TextSelection,
};
use unicode_segmentation::UnicodeSegmentation;

fn units(text: &str) -> impl Iterator<Item = u8> + '_ {
    text.graphemes(true).flat_map(|grapheme| {
        // AccessKit stores a unit length in one byte. An unusually long combining
        // sequence must fall back to scalar boundaries instead of truncating its
        // length or making arbitrary web text panic during accessibility export.
        let whole = u8::try_from(grapheme.len()).ok();
        whole.into_iter().chain(
            grapheme
                .chars()
                .filter(move |_| whole.is_none())
                .map(|character| character.len_utf8() as u8),
        )
    })
}

impl BlockSelection {
    pub fn append_text(
        &self,
        block: usize,
        builder: &mut AccessibilityBuilder,
        path: &[usize],
        children: &mut Vec<NodeId>,
    ) {
        let text = self.index.body(block);
        let layout = self.layout.borrow();
        let mut node = Node::new(Role::TextRun);
        node.set_value(text);
        node.set_bounds(rect_to_accesskit(layout.rect));
        node.set_character_lengths(units(text).collect::<Vec<_>>());
        drop(layout);
        let id = builder.push_node(path, node, Vec::new());
        self.layout.borrow_mut().text_node = Some(id);
        children.push(id);
    }
}

impl State {
    fn accessible_position(&self, position: Position) -> Option<TextPosition> {
        let node = self.layouts.get(position.block)?.borrow().text_node?;
        let mut offset = 0;
        let character_index = units(self.index.body(position.block))
            .take_while(|length| {
                offset += usize::from(*length);
                offset <= position.offset
            })
            .count();
        Some(TextPosition {
            node,
            character_index,
        })
    }

    fn document_position(&self, position: TextPosition) -> Option<Position> {
        let block = self
            .layouts
            .iter()
            .position(|layout| layout.borrow().text_node == Some(position.node))?;
        let offset = units(self.index.body(block))
            .take(position.character_index)
            .map(usize::from)
            .sum();
        Some(self.index.clamp(Position { block, offset }))
    }

    pub fn append_document(
        &self,
        builder: &mut AccessibilityBuilder,
        path: &[usize],
        children: Vec<NodeId>,
    ) -> NodeId {
        let mut node = Node::new(Role::Document);
        node.set_label(self.labels.document);
        node.set_bounds(rect_to_accesskit(self.rect));
        node.set_read_only();
        node.add_action(Action::Focus);
        node.add_action(Action::SetTextSelection);
        let selection = self.view.selection.get();

        if let Some(anchor) = self.accessible_position(selection.anchor)
            && let Some(focus) = self.accessible_position(selection.focus)
        {
            node.set_text_selection(TextSelection { anchor, focus });
        }

        let id = builder.push_node(path, node, children);

        if self.view.focused.get() {
            builder.set_focus(id);
        }

        id
    }

    pub fn accessibility_action<T>(
        &mut self,
        content: &mut Column<T>,
        request: &ActionRequest,
    ) -> Update<T> {
        match (&request.action, &request.data) {
            (Action::Focus, _) => {
                content.clear_focus();
                Update::redraw_if(self.focus())
            }
            (Action::Blur, _) => Update::redraw_if(self.clear_focus()),
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(selection))) => {
                if let Some(anchor) = self.document_position(selection.anchor)
                    && let Some(focus) = self.document_position(selection.focus)
                {
                    content.clear_focus();
                    self.focus();
                    self.view.selection.set(Selection { anchor, focus });
                    return Update::redraw();
                }

                Update::none()
            }
            _ => Update::none(),
        }
    }
}
