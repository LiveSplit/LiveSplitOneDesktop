//! Hit testing and caret navigation over final, cached Markdown paragraph shapes.
//! Positions stay in window coordinates; temporary flex measurements are never
//! published here. No geometry query allocates or mutates a selection.

use crate::{
    graphics::{Point, Rect, text::Affinity},
    markdown::selection::Position,
    text_input::{
        CaretPosition, WrapSpace, caret_rect_for_display, hit_offsets, line_at, line_edge,
        word_drag_offset,
    },
    widgets::markdown::{selection::State, shape::Shape},
};
use accesskit::NodeId;
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(crate) struct BlockLayout {
    pub text_node: Option<NodeId>,
    pub shape: Option<Rc<Shape>>,
    pub origin: Point,
    pub rect: Rect,
    pub caret: Cell<Option<(usize, Rect)>>,
}

/// What a pointer at a point means in the document.
#[derive(Clone, Copy)]
pub(crate) struct Hit {
    /// Where a caret placed there goes.
    pub caret: Position,
    /// Which line that caret belongs to at a soft wrap (upstream right of a
    /// wrapped line's end).
    pub affinity: Affinity,
    /// Word lookup uses the clicked character on a press and the caret's
    /// side of a word boundary during a word drag.
    pub word: Position,
}

impl State {
    /// Resolve the caret and word against the same shaped hit. Only a word
    /// drag needs the additional boundary lookup at soft wraps.
    pub fn hit(&self, point: Point, dragging_word: bool) -> Option<Hit> {
        // Final block bottoms are ordered, including equal-height cells in a
        // table row. Locate the nearest row in logarithmic time, then inspect
        // only that row's columns while dragging long documents.
        if self.layouts.is_empty() {
            return None;
        }

        let mut row = self
            .layouts
            .partition_point(|layout| layout.borrow().rect.bottom < point.y)
            .min(self.layouts.len() - 1);

        if row > 0 {
            let above = self.layouts[row - 1].borrow().rect;
            let below = self.layouts[row].borrow().rect;

            if (point.y - above.bottom).max(0.0) < (below.top - point.y).max(0.0) {
                row -= 1;
            }
        }

        let row_rect = self.layouts[row].borrow().rect;

        while row > 0 && self.layouts[row - 1].borrow().rect.top == row_rect.top {
            row -= 1;
        }

        let block = self.nearest_in_row(row, point.x)?;
        let layout = self.layouts[block].borrow();
        let shape = layout.shape.as_ref()?;
        let local = point - layout.origin;
        let hit = shape
            .paragraph
            .get_glyph_position_at_coordinate(Point::new(local.x, local.y));
        let offsets = hit_offsets(self.index.body(block), hit);
        Some(Hit {
            caret: Position {
                block,
                offset: offsets.caret,
            },
            affinity: offsets.affinity,
            word: Position {
                block,
                offset: if dragging_word {
                    word_drag_offset(&shape.paragraph, hit, offsets)
                } else {
                    offsets.character
                },
            },
        })
    }

    /// The shaped block of the row starting at block `row` (blocks sharing a
    /// top, like a table row's cells) horizontally nearest to `x`.
    fn nearest_in_row(&self, row: usize, x: f32) -> Option<usize> {
        let top = self.layouts.get(row)?.borrow().rect.top;
        let mut nearest = None;
        let mut distance = f32::INFINITY;

        for (index, layout) in self.layouts.iter().enumerate().skip(row) {
            let layout = layout.borrow();

            if layout.rect.top != top {
                break;
            }

            if layout.shape.is_none() {
                continue;
            }

            let dx = (layout.rect.left - x).max(0.0).max(x - layout.rect.right);

            if dx < distance {
                nearest = Some(index);
                distance = dx;
            }
        }

        nearest
    }

    /// The caret rectangle at `position` in window coordinates, before the
    /// character there.
    pub fn caret(&self, position: Position) -> Option<Rect> {
        self.caret_with(position, Affinity::Downstream)
    }

    /// The caret rectangle of the selection's focus, with its affinity.
    pub fn focus_caret(&self) -> Option<Rect> {
        self.caret_with(self.view.selection.get().focus, self.affinity)
    }

    /// The caret rectangle at `position` with `affinity`, in window
    /// coordinates. Each block caches its last downstream caret.
    pub fn caret_with(&self, position: Position, affinity: Affinity) -> Option<Rect> {
        let layout = self.layouts.get(position.block)?.borrow();
        let shape = layout.shape.as_ref()?;
        let text = self.index.body(position.block);
        let downstream = affinity == Affinity::Downstream;

        if downstream
            && let Some((offset, rect)) = layout.caret.get()
            && offset == position.offset
        {
            return Some(rect.with_offset(layout.origin));
        }

        // A read-only navigation anchor is one logical pixel wide; its height
        // follows the shaped line rather than a second independent font metric.
        let rect = caret_rect_for_display(
            &shape.paragraph,
            text,
            CaretPosition {
                offset: position.offset,
                affinity,
            },
            1.0,
            1.0,
        );

        if downstream {
            layout.caret.set(Some((position.offset, rect)));
        }

        Some(rect.with_offset(layout.origin))
    }

    /// The start or end of the visual line the caret at `position` is on
    /// (see `text_input::line_edge`), with its affinity. The document is
    /// read-only, so a soft-wrapped line ends before the whitespace it wraps
    /// at, as in Blink's non-editable text.
    pub fn line_edge(
        &self,
        position: Position,
        affinity: Affinity,
        end: bool,
    ) -> (Position, Affinity) {
        let edge = self.layouts.get(position.block).and_then(|layout| {
            let layout = layout.borrow();
            let paragraph = &layout.shape.as_ref()?.paragraph;
            let text = self.index.body(position.block);
            let caret = CaretPosition {
                offset: position.offset,
                affinity,
            };
            let line = line_at(paragraph, text, caret)?;
            line_edge(paragraph, text, line, end, WrapSpace::Collapsed)
        });

        edge.map_or((position, affinity), |edge| {
            (
                Position {
                    offset: edge.offset,
                    ..position
                },
                edge.affinity,
            )
        })
    }

    /// Where vertical movement from the caret at `position` starts: the
    /// visual line it is on, or, in a block laid out without lines such as
    /// a thematic break, that block, whose row the movement leaves first.
    fn start_of(&self, position: Position, affinity: Affinity) -> Option<Start> {
        let layout = self.layouts.get(position.block)?.borrow();
        let paragraph = &layout.shape.as_ref()?.paragraph;

        if paragraph.line_number() == 0 {
            return Some(Start::Lineless {
                block: position.block,
                top: layout.rect.top,
                center: (layout.rect.top + layout.rect.bottom) * 0.5,
            });
        }

        let caret = CaretPosition {
            offset: position.offset,
            affinity,
        };
        let line = line_at(paragraph, self.index.body(position.block), caret)?;
        Some(Start::Line(Line {
            block: position.block,
            line,
        }))
    }

    /// The first visual line below (or above) `start`; see `adjacent_line`.
    fn line_after(&self, start: Start, x: f32, down: bool) -> Option<Line> {
        match start {
            Start::Line(line) => self.adjacent_line(line, x, down),
            Start::Lineless { block, top, .. } => self.line_in_adjacent_row(block, top, x, down),
        }
    }

    /// The vertical window coordinate movement from `start` measures from.
    fn start_center(&self, start: Start) -> Option<f32> {
        match start {
            Start::Line(line) => self.line_center(line),
            Start::Lineless { center, .. } => Some(center),
        }
    }

    /// The visual line below (or above) `line`. Past a block's last (or
    /// first) line it continues in the block of the next (or previous) row
    /// of blocks horizontally nearest to the window coordinate `x`, so that
    /// a table column is kept; None after the document's last line or
    /// before its first.
    ///
    /// Each step moves to a later (or earlier) line of the same block or to
    /// another row, so repeating it always ends.
    fn adjacent_line(&self, line: Line, x: f32, down: bool) -> Option<Line> {
        let layout = self.layouts.get(line.block)?.borrow();
        let count = layout.shape.as_ref()?.paragraph.line_number();
        let within = if down {
            line.line.checked_add(1).filter(|&next| next < count)
        } else {
            line.line.checked_sub(1)
        };

        if let Some(within) = within {
            return Some(Line {
                line: within,
                ..line
            });
        }

        let top = layout.rect.top;
        drop(layout);
        self.line_in_adjacent_row(line.block, top, x, down)
    }

    /// The first (or last) line of the row of blocks below (or above) the
    /// row of `block`, whose top is `top`, in the block horizontally nearest
    /// to `x`; see `adjacent_line`.
    fn line_in_adjacent_row(
        &self,
        mut block: usize,
        mut top: f32,
        x: f32,
        down: bool,
    ) -> Option<Line> {
        // A block laid out without lines, such as a thematic break, has no
        // line to stop on: pass its row as if the block were not shaped.
        // Each pass moves to another row, so this ends at the first or last.
        loop {
            let row = self.adjacent_row(block, top, down)?;
            block = self.nearest_in_row(row, x)?;
            let layout = self.layouts[block].borrow();
            let count = layout.shape.as_ref()?.paragraph.line_number();

            if let Some(last) = count.checked_sub(1) {
                let line = if down { 0 } else { last };
                return Some(Line { block, line });
            }

            top = layout.rect.top;
        }
    }

    /// The vertical window coordinate of `line`'s center, from its retained
    /// metrics.
    fn line_center(&self, line: Line) -> Option<f32> {
        let layout = self.layouts.get(line.block)?.borrow();
        let metrics = layout
            .shape
            .as_ref()?
            .paragraph
            .get_line_metrics_at(line.line)?;
        let center = metrics.baseline + (metrics.descent - metrics.ascent) * 0.5;
        Some(layout.origin.y + center as f32)
    }

    /// The caret one visual line above or below the caret at `position`, at
    /// the horizontal window coordinate `x` (see `adjacent_line`); None
    /// before the document's first line or after its last.
    pub fn line_step(
        &self,
        position: Position,
        affinity: Affinity,
        x: f32,
        down: bool,
    ) -> Option<(Position, Affinity)> {
        let start = self.start_of(position, affinity)?;
        self.line_hit(self.line_after(start, x, down)?, x)
    }

    /// The first block of the row of blocks below (or above) the row of
    /// `block`, whose top is `top`. Blocks are in document order, and the
    /// blocks of a row share their top.
    fn adjacent_row(&self, block: usize, top: f32, down: bool) -> Option<usize> {
        let shaped = |index: &usize| self.layouts[*index].borrow().shape.is_some();

        if down {
            (block + 1..self.layouts.len())
                .filter(shaped)
                .find(|&index| self.layouts[index].borrow().rect.top > top)
        } else {
            let above = (0..block)
                .rev()
                .filter(shaped)
                .find(|&index| self.layouts[index].borrow().rect.top < top)?;
            let row_top = self.layouts[above].borrow().rect.top;
            let mut first = above;

            while first > 0 && self.layouts[first - 1].borrow().rect.top == row_top {
                first -= 1;
            }

            Some(first)
        }
    }

    /// The caret on `line` at the horizontal window coordinate `x`, from the
    /// line's retained metrics rather than a guessed height.
    fn line_hit(&self, line: Line, x: f32) -> Option<(Position, Affinity)> {
        let layout = self.layouts.get(line.block)?.borrow();
        let paragraph = &layout.shape.as_ref()?.paragraph;
        let metrics = paragraph.get_line_metrics_at(line.line)?;
        let center = metrics.baseline + (metrics.descent - metrics.ascent) * 0.5;
        let hit = paragraph
            .get_glyph_position_at_coordinate(Point::new(x - layout.origin.x, center as f32));
        let offsets = hit_offsets(self.index.body(line.block), hit);

        Some((
            Position {
                block: line.block,
                offset: offsets.caret,
            },
            offsets.affinity,
        ))
    }

    /// The caret a page above or below, as Chromium's page movement finds it
    /// (`SelectionModifier::ModifyWithPageGranularity`): line by line while
    /// the line stays within `distance` of the start, but at least one line,
    /// then at `x` on the line reached. None before the first line or after
    /// the last.
    ///
    /// The walk compares retained line metrics and hit tests only the line
    /// it ends on, so a page through long wrapped text costs one step per
    /// line rather than a text conversion per line.
    pub fn page_step(
        &self,
        position: Position,
        affinity: Affinity,
        x: f32,
        down: bool,
        distance: f32,
    ) -> Option<(Position, Affinity)> {
        let mut current = self.start_of(position, affinity)?;
        let start = self.start_center(current)?;
        let mut reached = None;

        while let Some(next) = self.line_after(current, x, down) {
            let y = self.line_center(next)?;
            let travelled = if down { y - start } else { start - y };

            if travelled > distance && reached.is_some() {
                break;
            }

            reached = Some(next);
            current = Start::Line(next);

            if travelled > distance {
                break;
            }
        }

        self.line_hit(reached?, x)
    }

    /// Chromium's paragraph movement (Ctrl+Up/Down): line by line until the
    /// caret leaves the block, a Markdown paragraph, then at `x` on the
    /// first line reached outside it. None before the first line or after
    /// the last. Like `page_step`, it hit tests only that line.
    pub fn paragraph_step(
        &self,
        position: Position,
        affinity: Affinity,
        x: f32,
        down: bool,
    ) -> Option<(Position, Affinity)> {
        let mut current = self.start_of(position, affinity)?;

        loop {
            let line = self.line_after(current, x, down)?;

            if line.block != position.block {
                return self.line_hit(line, x);
            }

            current = Start::Line(line);
        }
    }
}

/// A visual line of the document: a block and one of its laid-out lines.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Line {
    block: usize,
    line: usize,
}

/// Where vertical movement starts; see `start_of`.
#[derive(Clone, Copy)]
enum Start {
    Line(Line),
    /// A block laid out without lines, by its top and vertical center in
    /// window coordinates.
    Lineless {
        block: usize,
        top: f32,
        center: f32,
    },
}
