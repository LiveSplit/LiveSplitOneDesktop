//! The table layout engine used by [`super::table::Table`]: a two-column Taffy grid
//! whose row heights come from measuring each label/value pair.
//!
//! Like [`super::flex_layout`], the cache is keyed on the container rectangle and the
//! style, and on a hit the children are still re-measured at the recorded widths so a
//! child whose size changed invalidates the layout.
//!
//! Children must be consecutive label/value pairs with an even length; this module
//! computes rectangles but does not lay out or draw widgets.

use skia_safe::{FontMgr, Rect};
use taffy::prelude::{AvailableSpace, Display, FromLength, Style, TaffyTree, auto, length, zero};

use super::{
    geometry::{rect_matches, widget_measure_matches},
    table_style::TableStyle,
};
use crate::{
    GuiResult,
    widgets::{Insets, Widget, WidgetMeasure},
};

#[derive(Default)]
pub(super) struct TableLayoutCache {
    valid: bool,
    rect: Rect,
    style: Option<TableStyle>,
    row_rects: Vec<Rect>,
    child_rects: Vec<Rect>,
    child_available_widths: Vec<f32>,
    child_measures: Vec<WidgetMeasure>,
}

pub(super) fn compute_table_layout<Message>(
    cache: &mut TableLayoutCache,
    children: &mut [Box<dyn Widget<Message>>],
    font_manager: &FontMgr,
    rect: Rect,
    style: &TableStyle,
) -> GuiResult<(Vec<Rect>, Vec<Rect>)> {
    if table_layout_cache_matches(cache, children, font_manager, rect, style)? {
        return Ok((cache.row_rects.clone(), cache.child_rects.clone()));
    }

    let (row_heights, child_available_widths, child_measures) =
        measure_table_layout_inputs(children, font_manager, rect.width(), style)?;

    if row_heights.is_empty() {
        cache.valid = true;
        cache.rect = rect;
        cache.style = Some(style.clone());
        cache.row_rects.clear();
        cache.child_rects.clear();
        cache.child_available_widths = child_available_widths;
        cache.child_measures = child_measures;
        return Ok((Vec::new(), Vec::new()));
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

    cache.valid = true;
    cache.rect = rect;
    cache.style = Some(style.clone());
    cache.row_rects = row_rects.clone();
    cache.child_rects = child_rects.clone();
    cache.child_available_widths = child_available_widths;
    cache.child_measures = child_measures;

    Ok((row_rects, child_rects))
}

fn table_layout_cache_matches<Message>(
    cache: &mut TableLayoutCache,
    children: &mut [Box<dyn Widget<Message>>],
    font_manager: &FontMgr,
    rect: Rect,
    style: &TableStyle,
) -> GuiResult<bool> {
    if !cache.valid
        || !rect_matches(cache.rect, rect)
        || cache
            .style
            .as_ref()
            .is_none_or(|cached| !table_style_matches(cached, style))
        || cache.child_rects.len() != children.len()
        || cache.child_available_widths.len() != children.len()
        || cache.child_measures.len() != children.len()
    {
        return Ok(false);
    }

    for (child, (available_width, cached_measure)) in children.iter_mut().zip(
        cache
            .child_available_widths
            .iter()
            .copied()
            .zip(cache.child_measures.iter().copied()),
    ) {
        let measure = child.measure(font_manager, available_width)?;
        if !widget_measure_matches(measure, cached_measure) {
            return Ok(false);
        }
    }

    Ok(true)
}

fn measure_table_layout_inputs<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    font_manager: &FontMgr,
    available_width: f32,
    style: &TableStyle,
) -> GuiResult<(Vec<f32>, Vec<f32>, Vec<WidgetMeasure>)> {
    let [left_width, right_width] = table_inner_widths(available_width, style);
    let mut row_heights = Vec::with_capacity(children.len() / 2);
    let mut child_available_widths = Vec::with_capacity(children.len());
    let mut child_measures = Vec::with_capacity(children.len());

    for row_index in 0..(children.len() / 2) {
        let left = children[row_index * 2].measure(font_manager, left_width)?;
        let right = children[row_index * 2 + 1].measure(font_manager, right_width)?;
        child_available_widths.push(left_width);
        child_measures.push(left);
        child_available_widths.push(right_width);
        child_measures.push(right);
        row_heights.push(
            style.min_row_height.max(
                (left.height + style.left_cell_padding.top + style.left_cell_padding.bottom).max(
                    right.height + style.right_cell_padding.top + style.right_cell_padding.bottom,
                ),
            ),
        );
    }

    Ok((row_heights, child_available_widths, child_measures))
}

fn table_style_matches(left: &TableStyle, right: &TableStyle) -> bool {
    left.odd_fill == right.odd_fill
        && left.even_fill == right.even_fill
        && left.border == right.border
        && left.border_width.to_bits() == right.border_width.to_bits()
        && insets_match(left.left_cell_padding, right.left_cell_padding)
        && insets_match(left.right_cell_padding, right.right_cell_padding)
        && left.min_row_height.to_bits() == right.min_row_height.to_bits()
        && left.right_column_width.to_bits() == right.right_column_width.to_bits()
}

fn insets_match(left: Insets, right: Insets) -> bool {
    left.left.to_bits() == right.left.to_bits()
        && left.right.to_bits() == right.right.to_bits()
        && left.top.to_bits() == right.top.to_bits()
        && left.bottom.to_bits() == right.bottom.to_bits()
}

pub(super) fn measure_table_row_heights<Message>(
    children: &mut [Box<dyn Widget<Message>>],
    font_manager: &FontMgr,
    available_width: f32,
    style: &TableStyle,
) -> GuiResult<Vec<f32>> {
    let [left_width, right_width] = table_inner_widths(available_width, style);
    let mut row_heights = Vec::with_capacity(children.len() / 2);

    for row_index in 0..(children.len() / 2) {
        let left = children[row_index * 2].measure(font_manager, left_width)?;
        let right = children[row_index * 2 + 1].measure(font_manager, right_width)?;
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
    let right_outer_width = style.right_column_width.min(total_width * 0.5).max(0.0);
    let left_outer_width = (total_width - right_outer_width).max(0.0);
    [left_outer_width, right_outer_width]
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
