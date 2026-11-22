//! Pure measurement and placement for stacked and wrapping children. Callers
//! provide measured sizes and use the same spacing rules for layout and paint.

use crate::{
    graphics::{Point, Rect},
    widgets::Measure,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct StackItem {
    pub height: f32,
    pub gap_after: f32,
}

impl StackItem {
    pub const fn new(height: f32) -> Self {
        Self {
            height,
            gap_after: 0.0,
        }
    }

    pub const fn with_gap(self, gap_after: f32) -> Self {
        Self { gap_after, ..self }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WrapLayoutStyle {
    /// Distribute spare width equally around the items on each line. The gaps
    /// below remain minimum distances, including on a partially filled line.
    pub space_evenly: bool,
    pub column_gap: f32,
    pub row_gap: f32,
}

pub fn measure_stack(items: &[StackItem]) -> f32 {
    items
        .iter()
        .fold(0.0, |height, item| height + item.height + item.gap_after)
        - items.last().map_or(0.0, |item| item.gap_after)
}

pub fn layout_stack(origin: Point, width: f32, items: &[StackItem]) -> Vec<Rect> {
    let mut rects = Vec::with_capacity(items.len());
    let mut cursor_y = origin.y;

    for item in items {
        rects.push(Rect::from_xywh(origin.x, cursor_y, width, item.height));
        cursor_y += item.height + item.gap_after;
    }

    rects
}

pub fn measure_wrap(width: f32, items: &[Measure], style: WrapLayoutStyle) -> Measure {
    let (_, height) = wrap_rows(Point::new(0.0, 0.0), width, items, style, false);
    Measure { width, height }
}

pub fn layout_wrap(
    origin: Point,
    width: f32,
    items: &[Measure],
    style: WrapLayoutStyle,
) -> Vec<Rect> {
    let (rects, _) = wrap_rows(origin, width, items, style, true);
    rects
}

fn wrap_rows(
    origin: Point,
    width: f32,
    items: &[Measure],
    style: WrapLayoutStyle,
    emit_rects: bool,
) -> (Vec<Rect>, f32) {
    if items.is_empty() {
        return (Vec::new(), 0.0);
    }

    let max_width = width.max(1.0);
    let mut rects = if emit_rects {
        Vec::with_capacity(items.len())
    } else {
        Vec::new()
    };

    let mut cursor_x = origin.x;
    let mut cursor_y = origin.y;
    let mut row_height = 0.0f32;
    let mut placed_any = false;

    for item in items {
        let next_width = item.width.min(max_width);
        let wraps =
            placed_any && cursor_x > origin.x && cursor_x + next_width > origin.x + max_width;

        if wraps {
            cursor_x = origin.x;
            cursor_y += row_height + style.row_gap;
            row_height = 0.0;
        }

        if emit_rects {
            rects.push(Rect::from_xywh(cursor_x, cursor_y, next_width, item.height));
        }

        cursor_x += next_width + style.column_gap;
        row_height = row_height.max(item.height);
        placed_any = true;
    }

    (rects, cursor_y + row_height - origin.y)
}
