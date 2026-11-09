//! Read-only document positions, Unicode selection and clipboard projections.
//! Positions use UTF-8 byte boundaries within a block; images occupy one object
//! character, matching the paragraph's placeholder. This layer never owns focus, windows,
//! drawing or a native clipboard, and cannot modify the underlying document.

mod containers;
mod export;
#[cfg(test)]
mod tests;

use crate::{
    markdown::{Content, Document},
    text_input::{
        next_grapheme_boundary, next_word_boundary, previous_grapheme_boundary,
        previous_word_boundary,
    },
};
use std::ops::Range;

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

pub(crate) struct Index {
    blocks: Vec<String>,
    empty: bool,
}

impl Index {
    /// Allocate once per document, never per frame. Object placeholders preserve
    /// a stable selectable range while asynchronous images load or fail.
    pub fn new(document: &Document) -> Self {
        let blocks: Vec<String> = document
            .blocks
            .iter()
            .map(|block| {
                block
                    .spans
                    .iter()
                    .map(|span| match &span.content {
                        Content::Text(text) => text.as_str(),
                        Content::Image { .. } => OBJECT,
                    })
                    .collect()
            })
            .collect();
        let empty = blocks.iter().all(String::is_empty);
        Self { blocks, empty }
    }

    pub fn body(&self, block: usize) -> &str {
        self.blocks.get(block).map_or("", String::as_str)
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

    pub fn step(&self, position: Position, backwards: bool, word: bool) -> Position {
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

        let offset = match (backwards, word) {
            (true, true) => previous_word_boundary(text, position.offset),
            (true, false) => previous_grapheme_boundary(text, position.offset),
            (false, true) => next_word_boundary(text, position.offset),
            (false, false) => next_grapheme_boundary(text, position.offset),
        };

        Position { offset, ..position }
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
