//! Hit testing and caret navigation over final, cached Markdown paragraph shapes.
//! Positions stay in window coordinates; temporary flex measurements are never
//! published here. No geometry query allocates or mutates a selection.

use crate::{
    graphics::{Point, Rect},
    markdown::selection::Position,
    text_input::{CaretPosition, caret_rect_for_display, hit_offsets, utf16_to_utf8},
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

impl State {
    pub fn hit(&self, point: Point) -> Option<Position> {
        self.hit_with_character(point).map(|(position, _)| position)
    }

    /// The caret position under `point`, and the position where the
    /// character under it starts (see `text_input::hit_offsets`).
    pub fn hit_with_character(&self, point: Point) -> Option<(Position, Position)> {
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

        let mut nearest = None;
        let mut distance = f32::INFINITY;

        for (index, layout) in self.layouts.iter().enumerate().skip(row) {
            let layout = layout.borrow();

            if layout.rect.top != row_rect.top {
                break;
            }

            if layout.shape.is_none() {
                continue;
            }

            let dx = (layout.rect.left - point.x)
                .max(0.0)
                .max(point.x - layout.rect.right);

            if dx < distance {
                nearest = Some(index);
                distance = dx;
            }
        }

        let block = nearest?;
        let layout = self.layouts[block].borrow();
        let shape = layout.shape.as_ref()?;
        let local = point - layout.origin;
        let hit = shape
            .paragraph
            .get_glyph_position_at_coordinate(Point::new(local.x, local.y));
        let offsets = hit_offsets(self.index.body(block), hit);
        Some((
            Position {
                block,
                offset: offsets.caret,
            },
            Position {
                block,
                offset: offsets.character,
            },
        ))
    }

    pub fn caret(&self, position: Position) -> Option<Rect> {
        let layout = self.layouts.get(position.block)?.borrow();
        let shape = layout.shape.as_ref()?;
        let text = self.index.body(position.block);

        if let Some((offset, rect)) = layout.caret.get()
            && offset == position.offset
        {
            return Some(rect.with_offset(layout.origin));
        }

        // A read-only navigation anchor is one logical pixel wide; its height
        // follows the shaped line rather than a second independent font metric.
        // Markdown positions carry no affinity yet: a caret at a soft wrap
        // shows at the next line's start.
        let rect = caret_rect_for_display(
            &shape.paragraph,
            text,
            CaretPosition::downstream(position.offset),
            1.0,
            1.0,
        );
        layout.caret.set(Some((position.offset, rect)));
        Some(rect.with_offset(layout.origin))
    }

    pub fn line_edge(&self, position: Position, end: bool) -> Position {
        let Some(caret) = self.caret(position) else {
            return position;
        };
        let layout = self.layouts[position.block].borrow();
        let Some(shape) = &layout.shape else {
            return position;
        };
        let hit = shape.paragraph.get_glyph_position_at_coordinate(Point::new(
            if end { layout.rect.width() } else { 0.0 },
            caret.center_y() - layout.origin.y,
        ));
        Position {
            offset: utf16_to_utf8(self.index.body(position.block), hit.position as usize),
            ..position
        }
    }
}
