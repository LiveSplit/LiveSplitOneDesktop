//! The flex layout engine shared by [`super::column::Column`], [`super::row::Row`] and
//! [`super::wrap::Wrap`]: it maps the children's flex properties and measures onto a
//! Taffy flex tree and caches the resulting rectangles.
//!
//! The cache is keyed on the container rectangle, the flex kind and every child's flex
//! properties; on a hit the children are still re-measured (at the widths recorded in the
//! cache) so a child whose size changed invalidates the layout.

use skia_safe::{FontMgr, Rect};
use taffy::prelude::{
    AlignItems, AvailableSpace, Display, FlexDirection, FlexWrap, Style, TaffyTree, auto, length,
    percent, zero,
};

use super::{
    align::VerticalAlign,
    geometry::{rect_matches, widget_measure_matches},
};
use crate::{
    GuiResult,
    widgets::{FlexProperties, Widget, WidgetMeasure, WrapLayoutStyle},
};

#[derive(Clone, Copy)]
pub(super) enum FlexKind {
    Column {
        spacing: f32,
    },
    Row {
        spacing: f32,
        vertical_align: VerticalAlign,
    },
    Wrap {
        style: WrapLayoutStyle,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlexLayoutKindKey {
    Column {
        spacing_bits: u32,
    },
    Row {
        spacing_bits: u32,
        vertical_align: u8,
    },
    Wrap {
        column_gap_bits: u32,
        row_gap_bits: u32,
    },
}

#[derive(Default)]
pub(super) struct FlexLayoutCache {
    valid: bool,
    rect: Rect,
    kind: Option<FlexLayoutKindKey>,
    child_rects: Vec<Rect>,
    child_available_widths: Vec<f32>,
    child_measures: Vec<WidgetMeasure>,
    child_flex: Vec<FlexProperties>,
}

pub(super) fn compute_flex_child_rects<Message>(
    cache: &mut FlexLayoutCache,
    children: &mut [Box<dyn Widget<Message>>],
    font_manager: &FontMgr,
    rect: Rect,
    kind: FlexKind,
) -> GuiResult<Vec<Rect>> {
    // FIXME: Flex and table layout caches below solve the same problem with
    // separate invalidation logic: decide whether child flex/style/measures are
    // unchanged and reuse rects. A shared layout-cache primitive would make
    // focus scrolling and relayout bugs easier to diagnose because every
    // container would invalidate on the same set of inputs.
    if flex_layout_cache_matches(cache, children, rect, kind) {
        let cached_rects = cache.child_rects.clone();
        let cached_available_widths = cache.child_available_widths.clone();
        let cached_measures = cache.child_measures.clone();

        let mut cache_still_valid = true;
        for (child, (available_width, cached_measure)) in children
            .iter_mut()
            .zip(cached_available_widths.into_iter().zip(cached_measures))
        {
            let measure = child.measure(font_manager, available_width)?;
            if !widget_measure_matches(measure, cached_measure) {
                cache_still_valid = false;
                break;
            }
        }

        if cache_still_valid {
            return Ok(cached_rects);
        }
    }

    let mut tree = TaffyTree::<usize>::new();
    let mut measured_available_widths = vec![0.0; children.len()];
    let mut measured_sizes = vec![WidgetMeasure::default(); children.len()];
    let mut measured_children = vec![false; children.len()];
    let child_nodes = children
        .iter()
        .enumerate()
        .map(|(index, child)| {
            tree.new_leaf_with_context(child_style(kind, child.flex_properties()), index)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let root = tree.new_with_children(root_style(kind, rect), &child_nodes)?;

    let mut measure_error = None;
    tree.compute_layout_with_measure(
        root,
        taffy::geometry::Size {
            width: AvailableSpace::Definite(rect.width().max(0.0)),
            height: AvailableSpace::Definite(rect.height().max(0.0)),
        },
        |inputs, _node_id, node_context, style| {
            // Taffy's callback now owns the whole leaf layout, not only content
            // measurement. Keep its constraint/padding calculations around our
            // widget measurement so flex sizing and wrapping retain their old
            // behavior. Our generated styles do not contain CSS calc values.
            taffy::compute_leaf_layout(
                inputs,
                style,
                |_, _| 0.0,
                |known_dimensions, available_space| {
                    let Some(index) = node_context.map(|index| *index) else {
                        return taffy::geometry::Size::ZERO;
                    };

                    let available_width =
                        known_dimensions
                            .width
                            .unwrap_or_else(|| match available_space.width {
                                AvailableSpace::Definite(width) => width,
                                AvailableSpace::MinContent => 0.0,
                                AvailableSpace::MaxContent => rect.width().max(0.0),
                            });

                    let available_width = available_width.max(0.0);

                    match children[index].measure(font_manager, available_width) {
                        Ok(measure) => {
                            measured_available_widths[index] = available_width;
                            measured_sizes[index] = measure;
                            measured_children[index] = true;
                            taffy::geometry::Size {
                                width: known_dimensions.width.unwrap_or(measure.width),
                                height: known_dimensions.height.unwrap_or(measure.height),
                            }
                        }
                        Err(error) => {
                            measure_error = Some(error);
                            taffy::geometry::Size::ZERO
                        }
                    }
                },
            )
        },
    )?;

    if let Some(error) = measure_error {
        cache.valid = false;
        return Err(error);
    }

    for index in 0..children.len() {
        if measured_children[index] {
            continue;
        }

        let available_width = rect.width().max(0.0);
        measured_available_widths[index] = available_width;
        measured_sizes[index] = children[index].measure(font_manager, available_width)?;
    }

    let child_rects = child_nodes
        .into_iter()
        .map(|node| {
            let layout = tree.layout(node)?;
            Ok(Rect::from_xywh(
                rect.left + layout.location.x,
                rect.top + layout.location.y,
                layout.size.width,
                layout.size.height,
            ))
        })
        .collect::<GuiResult<Vec<_>>>()?;

    cache.valid = true;
    cache.rect = rect;
    cache.kind = Some(flex_layout_kind_key(kind));
    cache.child_rects = child_rects.clone();
    cache.child_available_widths = measured_available_widths;
    cache.child_measures = measured_sizes;
    cache.child_flex = children
        .iter()
        .map(|child| child.flex_properties())
        .collect();

    Ok(child_rects)
}

fn flex_layout_cache_matches<Message>(
    cache: &FlexLayoutCache,
    children: &[Box<dyn Widget<Message>>],
    rect: Rect,
    kind: FlexKind,
) -> bool {
    cache.valid
        && cache.kind == Some(flex_layout_kind_key(kind))
        && rect_matches(cache.rect, rect)
        && cache.child_rects.len() == children.len()
        && cache.child_available_widths.len() == children.len()
        && cache.child_measures.len() == children.len()
        && cache.child_flex.len() == children.len()
        && children
            .iter()
            .zip(&cache.child_flex)
            .all(|(child, cached_flex)| {
                flex_properties_match(child.flex_properties(), *cached_flex)
            })
}

fn flex_layout_kind_key(kind: FlexKind) -> FlexLayoutKindKey {
    match kind {
        FlexKind::Column { spacing } => FlexLayoutKindKey::Column {
            spacing_bits: spacing.to_bits(),
        },
        FlexKind::Row {
            spacing,
            vertical_align,
        } => FlexLayoutKindKey::Row {
            spacing_bits: spacing.to_bits(),
            vertical_align: vertical_align_key(vertical_align),
        },
        FlexKind::Wrap { style } => FlexLayoutKindKey::Wrap {
            column_gap_bits: style.column_gap.to_bits(),
            row_gap_bits: style.row_gap.to_bits(),
        },
    }
}

fn vertical_align_key(vertical_align: VerticalAlign) -> u8 {
    match vertical_align {
        VerticalAlign::Start => 0,
        VerticalAlign::Center => 1,
        VerticalAlign::End => 2,
        VerticalAlign::Stretch => 3,
    }
}

fn flex_properties_match(left: FlexProperties, right: FlexProperties) -> bool {
    option_f32_bits(left.grow) == option_f32_bits(right.grow)
        && option_f32_bits(left.shrink) == option_f32_bits(right.shrink)
        && option_f32_bits(left.min_width) == option_f32_bits(right.min_width)
        && option_f32_bits(left.min_height) == option_f32_bits(right.min_height)
}

fn option_f32_bits(value: Option<f32>) -> Option<u32> {
    value.map(f32::to_bits)
}

fn root_style(kind: FlexKind, rect: Rect) -> Style {
    match kind {
        FlexKind::Column { spacing } => Style {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            size: taffy::geometry::Size {
                width: length(rect.width().max(0.0)),
                height: length(rect.height().max(0.0)),
            },
            gap: taffy::geometry::Size {
                width: zero(),
                height: length(spacing),
            },
            ..Default::default()
        },
        FlexKind::Row {
            spacing,
            vertical_align,
        } => Style {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            align_items: Some(vertical_align_to_align_items(vertical_align)),
            size: taffy::geometry::Size {
                width: length(rect.width().max(0.0)),
                height: length(rect.height().max(0.0)),
            },
            gap: taffy::geometry::Size {
                width: length(spacing),
                height: zero(),
            },
            ..Default::default()
        },
        FlexKind::Wrap { style } => Style {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            align_items: Some(AlignItems::START),
            size: taffy::geometry::Size {
                width: length(rect.width().max(0.0)),
                height: length(rect.height().max(0.0)),
            },
            gap: taffy::geometry::Size {
                width: length(style.column_gap),
                height: length(style.row_gap),
            },
            ..Default::default()
        },
    }
}

fn child_style(kind: FlexKind, overrides: FlexProperties) -> Style {
    let mut style = match kind {
        FlexKind::Column { .. } => Style {
            size: taffy::geometry::Size {
                width: percent(1.0f32),
                height: auto(),
            },
            flex_shrink: 0.0,
            ..Default::default()
        },
        FlexKind::Row { .. } => Style {
            size: taffy::geometry::Size {
                width: auto(),
                height: auto(),
            },
            flex_grow: 0.0,
            flex_shrink: 1.0,
            min_size: taffy::geometry::Size {
                width: zero(),
                height: zero(),
            },
            ..Default::default()
        },
        FlexKind::Wrap { .. } => Style {
            size: taffy::geometry::Size {
                width: auto(),
                height: auto(),
            },
            flex_grow: 0.0,
            flex_shrink: 0.0,
            ..Default::default()
        },
    };

    if let Some(grow) = overrides.grow {
        style.flex_grow = grow;
    }

    if let Some(shrink) = overrides.shrink {
        style.flex_shrink = shrink;
    }

    if let Some(min_width) = overrides.min_width {
        style.min_size.width = length(min_width);
    }

    if let Some(min_height) = overrides.min_height {
        style.min_size.height = length(min_height);
    }

    style
}

fn vertical_align_to_align_items(vertical_align: VerticalAlign) -> AlignItems {
    match vertical_align {
        VerticalAlign::Start => AlignItems::START,
        VerticalAlign::Center => AlignItems::CENTER,
        VerticalAlign::End => AlignItems::END,
        VerticalAlign::Stretch => AlignItems::STRETCH,
    }
}
