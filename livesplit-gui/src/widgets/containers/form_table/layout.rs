//! The table layout engine used by [`super::Table`]: a two-column Taffy grid
//! whose row heights come from measuring each label/value pair.
//!
//! Like the [flex layout cache](crate::widgets::containers::flex::layout), this cache
//! keys on the container rectangle and style. On a hit, children are re-measured at
//! the recorded widths so a child whose size changed invalidates the layout.
//!
//! Children must be consecutive label/value pairs with an even length; this module
//! computes rectangles but does not lay out or draw widgets.
//! Returned geometry borrows only the cache, not children, so placement can use
//! those slices directly. Row painting reads the same stored rectangles.

use crate::{
    FontContext, GuiResult,
    appearance::styles::{TableColumn, TableStyle},
    graphics::Rect,
    widgets::{
        Insets, Widget,
        containers::layout::{
            cache::{LayoutCache, LayoutReuse},
            child_measurement::ChildMeasurement,
        },
    },
};
use taffy::prelude::{AvailableSpace, Display, FromLength, Style, TaffyTree, auto, length, zero};

#[derive(Default)]
pub(crate) struct TableLayoutCache {
    inputs: LayoutCache<TableStyle>,
    row_rects: Vec<Rect>,
    child_rects: Vec<Rect>,
}

impl TableLayoutCache {
    // The cache is the sole geometry owner. Painting may still use the last
    // completed geometry if a subsequent layout attempt returns an error.
    pub(crate) fn row_rects(&self) -> &[Rect] {
        &self.row_rects
    }

    /// The children's rectangles from the last completed layout, in child order.
    pub(crate) fn child_rects(&self) -> &[Rect] {
        &self.child_rects
    }
}

pub(crate) fn compute_table_layout<'cache, Message>(
    cache: &'cache mut TableLayoutCache,
    children: &mut [Box<dyn Widget<Message>>],
    fonts: &FontContext,
    rect: Rect,
    style: &TableStyle,
) -> GuiResult<(&'cache [Rect], &'cache [Rect])> {
    let reuse = cache.inputs.reuse(children, fonts, rect, |cached, _| {
        table_style_matches(cached, style)
    })?;

    if reuse != LayoutReuse::Recompute {
        reuse.apply(&mut cache.row_rects);
        reuse.apply(&mut cache.child_rects);
        return Ok((&cache.row_rects, &cache.child_rects));
    }

    let (row_heights, child_measures) =
        measure_table_layout_inputs(children, fonts, rect.width(), style)?;

    if row_heights.is_empty() {
        cache.row_rects.clear();
        cache.child_rects.clear();
        cache.inputs.publish(rect, style.clone(), child_measures);
        return Ok((&cache.row_rects, &cache.child_rects));
    }

    let mut tree = TaffyTree::<usize>::new();
    let child_nodes = children
        .iter()
        .enumerate()
        .map(|(index, _)| tree.new_leaf_with_context(table_child_style(), index))
        .collect::<Result<Vec<_>, _>>()?;
    let root = tree.new_with_children(table_root_style(rect, &row_heights, style), &child_nodes)?;

    tree.compute_layout(
        root,
        taffy::geometry::Size {
            width: AvailableSpace::Definite(rect.width().max(0.0)),
            height: AvailableSpace::Definite(rect.height().max(0.0)),
        },
    )?;

    let mut row_rects = Vec::with_capacity(children.len() / 2);
    let mut child_rects = Vec::with_capacity(children.len());

    for row_index in 0..(children.len() / 2) {
        let left_rect = table_layout_rect(&tree, child_nodes[row_index * 2], rect)?;
        let right_rect = table_layout_rect(&tree, child_nodes[row_index * 2 + 1], rect)?;
        row_rects.push(union_rect(left_rect, right_rect));
        child_rects.push(left_rect);
        child_rects.push(right_rect);
    }

    cache.row_rects = row_rects;
    cache.child_rects = child_rects;
    cache.inputs.publish(rect, style.clone(), child_measures);

    Ok((&cache.row_rects, &cache.child_rects))
}

fn measure_table_layout_inputs<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    fonts: &FontContext,
    available_width: f32,
    style: &TableStyle,
) -> GuiResult<(Vec<f32>, Vec<ChildMeasurement>)> {
    let [left_width, right_width] = table_inner_widths(available_width, style);
    let mut row_heights = Vec::with_capacity(children.len() / 2);
    let mut child_measures = Vec::with_capacity(children.len());

    for row_index in 0..(children.len() / 2) {
        let left = children[row_index * 2].measure(fonts, left_width)?;
        let right = children[row_index * 2 + 1].measure(fonts, right_width)?;
        child_measures.push(ChildMeasurement::new(left_width, left));
        child_measures.push(ChildMeasurement::new(right_width, right));

        row_heights.push(
            style.min_row_height.max(
                (left.height + style.left_cell_padding.top + style.left_cell_padding.bottom).max(
                    right.height + style.right_cell_padding.top + style.right_cell_padding.bottom,
                ),
            ),
        );
    }

    Ok((row_heights, child_measures))
}

fn table_style_matches(left: &TableStyle, right: &TableStyle) -> bool {
    left.odd_fill == right.odd_fill
        && left.even_fill == right.even_fill
        && left.border == right.border
        && left.border_width.to_bits() == right.border_width.to_bits()
        && insets_match(left.left_cell_padding, right.left_cell_padding)
        && insets_match(left.right_cell_padding, right.right_cell_padding)
        && left.min_row_height.to_bits() == right.min_row_height.to_bits()
        && left.constrained_column == right.constrained_column
}

fn insets_match(left: Insets, right: Insets) -> bool {
    left.left.to_bits() == right.left.to_bits()
        && left.right.to_bits() == right.right.to_bits()
        && left.top.to_bits() == right.top.to_bits()
        && left.bottom.to_bits() == right.bottom.to_bits()
}

pub(crate) fn measure_table_row_heights<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    fonts: &FontContext,
    available_width: f32,
    style: &TableStyle,
) -> GuiResult<Vec<f32>> {
    let [left_width, right_width] = table_inner_widths(available_width, style);
    let mut row_heights = Vec::with_capacity(children.len() / 2);

    for row_index in 0..(children.len() / 2) {
        let left = children[row_index * 2].measure(fonts, left_width)?;
        let right = children[row_index * 2 + 1].measure(fonts, right_width)?;

        row_heights.push(
            style.min_row_height.max(
                (left.height + style.left_cell_padding.top + style.left_cell_padding.bottom).max(
                    right.height + style.right_cell_padding.top + style.right_cell_padding.bottom,
                ),
            ),
        );
    }

    Ok(row_heights)
}

fn table_inner_widths(available_width: f32, style: &TableStyle) -> [f32; 2] {
    let [left_outer_width, right_outer_width] = table_outer_widths(available_width, style);
    [
        (left_outer_width - style.left_cell_padding.left - style.left_cell_padding.right).max(0.0),
        (right_outer_width - style.right_cell_padding.left - style.right_cell_padding.right)
            .max(0.0),
    ]
}

fn table_root_style(rect: Rect, row_heights: &[f32], style: &TableStyle) -> Style {
    let [left_outer_width, right_outer_width] = table_outer_widths(rect.width(), style);
    Style {
        display: Display::Grid,
        size: taffy::geometry::Size {
            width: length(rect.width().max(0.0)),
            height: length(rect.height().max(0.0)),
        },
        grid_template_columns: vec![
            taffy::style::TrackSizingFunction::from_length(left_outer_width).into(),
            taffy::style::TrackSizingFunction::from_length(right_outer_width).into(),
        ],
        grid_template_rows: row_heights
            .iter()
            .map(|height| taffy::style::TrackSizingFunction::from_length(*height).into())
            .collect::<Vec<_>>(),
        ..Default::default()
    }
}

fn table_outer_widths(available_width: f32, style: &TableStyle) -> [f32; 2] {
    let total_width = available_width.max(0.0);
    let limited = |width: f32| width.clamp(0.0, total_width * 0.5);
    match style.constrained_column {
        TableColumn::Right(width) => [total_width - limited(width), limited(width)],
        TableColumn::Left(width) => [limited(width), total_width - limited(width)],
    }
}

fn table_child_style() -> Style {
    Style {
        size: taffy::geometry::Size {
            width: auto(),
            height: auto(),
        },
        min_size: taffy::geometry::Size {
            width: zero(),
            height: zero(),
        },
        ..Default::default()
    }
}

fn table_layout_rect(
    tree: &TaffyTree<usize>,
    node: taffy::tree::NodeId,
    rect: Rect,
) -> Result<Rect, taffy::TaffyError> {
    let layout = tree.layout(node)?;
    Ok(Rect::from_xywh(
        rect.left + layout.location.x,
        rect.top + layout.location.y,
        layout.size.width,
        layout.size.height,
    ))
}

fn union_rect(left: Rect, right: Rect) -> Rect {
    let row_left = left.left.min(right.left);
    let row_top = left.top.min(right.top);
    let row_right = left.right.max(right.right);
    let row_bottom = left.bottom.max(right.bottom);
    Rect::from_xywh(
        row_left,
        row_top,
        row_right - row_left,
        row_bottom - row_top,
    )
}
