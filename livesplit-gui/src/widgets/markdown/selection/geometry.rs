//! Hit testing and caret navigation over final, cached Markdown paragraph shapes.
//! Positions stay in window coordinates; temporary flex measurements are never
//! published here. No geometry query allocates or mutates a selection.

use crate::{
    graphics::{Point, Rect, text::Affinity},
    markdown::selection::Position,
    text_input::{
        CaretPosition, WrapSpace, caret_rect_for_display, hit_offsets, line_at, line_edge,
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
    /// Where the character under the point starts (see
    /// `text_input::hit_offsets`).
    pub character: Position,
}

impl State {
    /// The caret position under `point`, its affinity, and where the
    /// character under it starts.
    pub fn hit(&self, point: Point) -> Option<Hit> {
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
            affinity: hit.affinity,
            character: Position {
                block,
                offset: offsets.character,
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

    /// The caret one visual line above or below the caret at `position`, at
    /// the horizontal window coordinate `x`. Past a block's first or last
    /// line it continues in the horizontally nearest block of the previous or
    /// next row of blocks, so that a table column is kept; None before the
    /// document's first line or after its last.
    pub fn line_step(
        &self,
        position: Position,
        affinity: Affinity,
        x: f32,
        down: bool,
    ) -> Option<(Position, Affinity)> {
        let layout = self.layouts.get(position.block)?.borrow();
        let paragraph = &layout.shape.as_ref()?.paragraph;
        let text = self.index.body(position.block);
        let caret = CaretPosition {
            offset: position.offset,
            affinity,
        };
        let line = line_at(paragraph, text, caret)?;
        let within = if down {
            line.checked_add(1)
                .filter(|&line| line < paragraph.line_number())
        } else {
            line.checked_sub(1)
        };

        if let Some(line) = within {
            return self.line_hit(position.block, line, x);
        }

        let top = layout.rect.top;
        drop(layout);

        let row = self.adjacent_row(position.block, top, down)?;
        let block = self.nearest_in_row(row, x)?;
        let line = if down {
            0
        } else {
            let layout = self.layouts[block].borrow();
            layout
                .shape
                .as_ref()?
                .paragraph
                .line_number()
                .checked_sub(1)?
        };
        self.line_hit(block, line, x)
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

    /// The caret on `line` of `block` at the horizontal window coordinate
    /// `x`, from the line's retained metrics rather than a guessed height.
    fn line_hit(&self, block: usize, line: usize, x: f32) -> Option<(Position, Affinity)> {
        let layout = self.layouts.get(block)?.borrow();
        let paragraph = &layout.shape.as_ref()?.paragraph;
        let metrics = paragraph.get_line_metrics_at(line)?;
        let center = metrics.baseline + (metrics.descent - metrics.ascent) * 0.5;
        let hit = paragraph
            .get_glyph_position_at_coordinate(Point::new(x - layout.origin.x, center as f32));
        let offsets = hit_offsets(self.index.body(block), hit);

        Some((
            Position {
                block,
                offset: offsets.caret,
            },
            hit.affinity,
        ))
    }

    /// The caret a page above or below, as Chromium's page movement finds it
    /// (`SelectionModifier::ModifyWithPageGranularity`): line by line at `x`
    /// while the line stays within `distance` of the start, but at least one
    /// line. None before the first line or after the last.
    pub fn page_step(
        &self,
        position: Position,
        affinity: Affinity,
        x: f32,
        down: bool,
        distance: f32,
    ) -> Option<(Position, Affinity)> {
        let start = self.caret_with(position, affinity)?.center_y();
        let mut current = (position, affinity);
        let mut reached = None;

        // Every step reaches another line, so the document bounds the loop.
        while let Some(next) = self.line_step(current.0, current.1, x, down) {
            let y = self.caret_with(next.0, next.1)?.center_y();
            let travelled = if down { y - start } else { start - y };

            if travelled > distance && reached.is_some() {
                break;
            }

            reached = Some(next);
            current = next;

            if travelled > distance {
                break;
            }
        }

        reached
    }

    /// Chromium's paragraph movement (Ctrl+Up/Down): line by line at `x`
    /// until the caret leaves the block, a Markdown paragraph. None before
    /// the first line or after the last.
    pub fn paragraph_step(
        &self,
        position: Position,
        affinity: Affinity,
        x: f32,
        down: bool,
    ) -> Option<(Position, Affinity)> {
        let mut current = (position, affinity);

        // Every step reaches another line, so the document bounds the loop.
        loop {
            let next = self.line_step(current.0, current.1, x, down)?;

            if next.0.block != position.block {
                return Some(next);
            }

            current = next;
        }
    }
}
