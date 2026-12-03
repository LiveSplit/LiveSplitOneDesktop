//! Read-only document semantics and selectable text-run positions.
//! Accessible indices count grapheme units, never UTF-8/UTF-16 offsets. Text-run
//! IDs are published explicitly with block geometry, and stale IDs are rejected.

use crate::{
    AccessibilityBuilder,
    accessibility::rect_to_accesskit,
    text::{accessible::text_run_lengths, markdown::selection::Position},
    widgets::{
        Column, Update, Widget,
        content::markdown::selection::{BlockSelection, State},
    },
};
use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId, Role, TextPosition, TextSelection,
};
use std::ops::Range;

/// AccessKit positions identify a run and a character within it. The editor
/// keeps UTF-8 offsets into the whole block, including inline image objects.
pub(crate) struct PublishedRun {
    id: NodeId,
    bytes: Range<usize>,
    separator: bool,
}

impl BlockSelection {
    pub(crate) fn register_run(&self, id: NodeId, bytes: Range<usize>) {
        self.layout.borrow_mut().text_runs.push(PublishedRun {
            id,
            bytes,
            separator: false,
        });
    }

    /// A separator belongs between two source blocks. Either endpoint must
    /// round-trip to the corresponding block without adding bytes to its text.
    pub(crate) fn register_separator(&self, id: NodeId, end: usize) {
        self.layout.borrow_mut().text_runs.push(PublishedRun {
            id,
            bytes: end..end,
            separator: true,
        });
    }
}

impl State {
    fn accessible_position(&self, position: Position) -> Option<TextPosition> {
        let layout = self.layouts.get(position.block)?.borrow();
        // At a shared boundary prefer the next run; the end of the block
        // belongs to the last run, including the empty run of a blank cell.
        let run = layout
            .text_runs
            .iter()
            .find(|run| position.offset < run.bytes.end)
            .or_else(|| layout.text_runs.iter().rev().find(|r| !r.separator))?;
        let text = &self.index.body(position.block)[run.bytes.clone()];
        let mut offset = run.bytes.start;
        let character_index = text_run_lengths(text)
            .take_while(|length| {
                offset += usize::from(*length);
                offset <= position.offset
            })
            .count();
        Some(TextPosition {
            node: run.id,
            character_index,
        })
    }

    fn document_position(&self, position: TextPosition) -> Option<Position> {
        self.layouts.iter().enumerate().find_map(|(block, layout)| {
            let layout = layout.borrow();
            let run = layout
                .text_runs
                .iter()
                .find(|run| run.id == position.node)?;
            if run.separator {
                if position.character_index > 1 {
                    return None;
                }
                return Some(if position.character_index == 0 {
                    Position {
                        block,
                        offset: run.bytes.start,
                    }
                } else {
                    Position {
                        block: block + 1,
                        offset: 0,
                    }
                });
            }
            let text = &self.index.body(block)[run.bytes.clone()];
            let mut lengths = text_run_lengths(text);
            let mut bytes = 0;
            for _ in 0..position.character_index {
                bytes += usize::from(lengths.next()?);
            }
            Some(Position {
                block,
                offset: run.bytes.start + bytes,
            })
        })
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
                    return self.select_from_outside(anchor, focus);
                }

                Update::none()
            }
            _ => Update::none(),
        }
    }
}
