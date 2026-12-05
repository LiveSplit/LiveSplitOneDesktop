//! Read-only document positions, Unicode selection and clipboard projections.
//! Positions use UTF-8 byte boundaries within a block; images occupy one object
//! character, matching the paragraph's placeholder. This layer never owns focus, windows,
//! drawing or a native clipboard, and cannot modify the underlying document.

mod containers;
mod export;
#[cfg(test)]
mod tests;

use crate::{
    graphics::text::TextDirection,
    text::{
        boundaries::{next_grapheme_boundary, previous_grapheme_boundary},
        markdown::{Content, Document},
        selection::TextUnits,
        words::{ClickUnit, Policy, Words},
    },
};
use std::{ops::Range, sync::OnceLock};

pub(crate) use export::Fragment;

/// A shaped image occupies a single UTF-16 unit, independently of its alt text.
pub(crate) const OBJECT: &str = "\u{fffc}";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Position {
    pub block: usize,
    pub offset: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Selection {
    pub anchor: Position,
    pub focus: Position,
}

impl Selection {
    pub fn ordered(self) -> (Position, Position) {
        if self.anchor <= self.focus {
            (self.anchor, self.focus)
        } else {
            (self.focus, self.anchor)
        }
    }

    pub fn is_empty(self) -> bool {
        self.anchor == self.focus
    }

    pub fn range_in(self, block: usize, length: usize) -> Range<usize> {
        let (start, end) = self.ordered();

        if block < start.block || block > end.block {
            return 0..0;
        }

        let start = if block == start.block {
            start.offset.min(length)
        } else {
            0
        };
        let end = if block == end.block {
            end.offset.min(length)
        } else {
            length
        };
        start.min(end)..end
    }
}

struct IndexedBlock {
    text: String,
    direction: TextDirection,
    /// Segment only blocks actually navigated by word. Eager segmentation
    /// would run the Thai LSTM model even for documents that are only read.
    words: OnceLock<Words>,
}

pub(crate) struct Index {
    blocks: Vec<IndexedBlock>,
    empty: bool,
}

impl Index {
    /// Allocate once per document, never per frame. Object placeholders preserve
    /// a stable selectable range while asynchronous images load or fail.
    pub fn new(document: &Document) -> Self {
        let blocks: Vec<_> = document
            .blocks
            .iter()
            .map(|block| IndexedBlock {
                text: block
                    .spans
                    .iter()
                    .map(|span| match &span.content {
                        Content::Text(text) => text.as_str(),
                        Content::Image { .. } => OBJECT,
                    })
                    .collect(),
                direction: block.direction(),
                words: OnceLock::new(),
            })
            .collect();
        let empty = blocks.iter().all(|block| block.text.is_empty());
        Self { blocks, empty }
    }

    pub fn body(&self, block: usize) -> &str {
        self.blocks.get(block).map_or("", |block| &block.text)
    }

    pub fn direction(&self, block: usize) -> TextDirection {
        self.blocks
            .get(block)
            .map_or(TextDirection::LTR, |block| block.direction)
    }

    pub fn end(&self) -> Position {
        let block = self.blocks.len().saturating_sub(1);
        Position {
            block,
            offset: self.body(block).len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.empty
    }

    pub fn clamp(&self, position: Position) -> Position {
        let block = position.block.min(self.blocks.len().saturating_sub(1));
        let text = self.body(block);
        let mut offset = position.offset.min(text.len());

        while !text.is_char_boundary(offset) {
            offset -= 1;
        }

        Position { block, offset }
    }

    /// The word analysis of one block. Formatting never splits a word: the
    /// block's text concatenates its spans, so `hel**lo**` is one word.
    /// None for a document without blocks, whose positions clamp to block 0.
    fn words(&self, block: usize) -> Option<&Words> {
        let block = self.blocks.get(block)?;
        Some(block.words.get_or_init(|| Words::new(&block.text)))
    }

    /// Move by one grapheme, crossing to the adjacent block at an edge.
    pub fn step(&self, position: Position, backwards: bool) -> Position {
        self.step_with(position, backwards, |text, offset| {
            if backwards {
                previous_grapheme_boundary(text, offset)
            } else {
                next_grapheme_boundary(text, offset)
            }
        })
    }

    /// Move by one word under the platform's `policy`. A block edge is a stop
    /// of its own, like a line break in a field.
    pub fn step_word(&self, position: Position, backwards: bool, policy: Policy) -> Position {
        // Clamped here as well as in `step_with`, so the analysis belongs to
        // the block the offset is in. The analysis is needed only inside a
        // block. An empty document has no block at all, and its only
        // position is both edges.
        let position = self.clamp(position);
        self.step_with(position, backwards, |_, offset| {
            let Some(words) = self.words(position.block) else {
                return offset;
            };

            if backwards {
                words.previous(offset)
            } else {
                words.next(offset, policy)
            }
        })
    }

    fn step_with(
        &self,
        position: Position,
        backwards: bool,
        within_block: impl FnOnce(&str, usize) -> usize,
    ) -> Position {
        let position = self.clamp(position);
        let text = self.body(position.block);

        if backwards && position.offset == 0 {
            let block = position.block.saturating_sub(1);

            return Position {
                block,
                offset: if position.block == 0 {
                    0
                } else {
                    self.body(block).len()
                },
            };
        }

        if !backwards && position.offset == text.len() {
            return if position == self.end() {
                position
            } else {
                Position {
                    block: position.block + 1,
                    offset: 0,
                }
            };
        }

        Position {
            offset: within_block(text, position.offset),
            ..position
        }
    }

    pub fn fragment(&self, document: &Document, selection: Selection) -> Fragment {
        export::fragment(
            document,
            self,
            Selection {
                anchor: self.clamp(selection.anchor),
                focus: self.clamp(selection.focus),
            },
        )
    }
}

impl TextUnits<Position> for &Index {
    /// What a double-click selects when the character under the pointer
    /// starts at `position` (see `Words::selection_at`).
    fn clicked_word(self, position: Position, policy: Policy) -> ClickUnit<Position> {
        let position = self.clamp(position);
        let Some(words) = self.words(position.block) else {
            return ClickUnit::new(position..position);
        };
        let clicked = words.selection_at(position.offset, policy);
        ClickUnit {
            unit: within(position.block, clicked.unit),
            click_end: Position {
                offset: clicked.click_end,
                ..position
            },
        }
    }

    /// The unit a word-granular drag adds at its resolved caret position
    /// (see `Words::unit_at`).
    fn word(self, position: Position) -> Range<Position> {
        let position = self.clamp(position);
        let range = self
            .words(position.block)
            .map_or(position.offset..position.offset, |words| {
                words.unit_at(position.offset)
            });
        within(position.block, range)
    }

    /// A whole block, which a triple-click selects.
    fn paragraph(self, position: Position) -> Range<Position> {
        let block = self.clamp(position).block;
        within(block, 0..self.body(block).len())
    }
}

fn within(block: usize, range: Range<usize>) -> Range<Position> {
    Position {
        block,
        offset: range.start,
    }..Position {
        block,
        offset: range.end,
    }
}
