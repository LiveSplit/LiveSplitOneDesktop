//! The flex layout engine shared by [`crate::widgets::containers::flex::column::Column`], [`crate::widgets::containers::flex::row::Row`] and
//! [`crate::widgets::containers::flex::wrap::Wrap`]: it maps the children's flex properties and measures onto a
//! Taffy flex tree and caches the resulting rectangles.
//!
//! The cache is keyed on the container rectangle, the flex kind and every child's flex
//! properties; on a hit the children are still re-measured (at the widths recorded in the
//! cache) so a child whose size changed invalidates the layout. Bounds that only
//! moved reuse the cached rectangles shifted by the same offset.
//! Output slices borrow only the cache, allowing callers to lay out children
//! without copying geometry. This module does not dispatch widget events or paint.

use crate::{
    FontContext, GuiResult,
    graphics::Rect,
    widgets::{
        FlexProperties, Widget, WrapLayoutStyle,
        containers::{
            align::VerticalAlign,
            layout::{
                cache::{LayoutCache, LayoutReuse},
                child_measurement::ChildMeasurement,
            },
        },
    },
};
use taffy::prelude::{
    AlignItems, AvailableSpace, Display, FlexDirection, FlexWrap, JustifyContent, Style, TaffyTree,
    auto, length, percent, zero,
};

#[derive(Clone, Copy)]
pub(crate) enum FlexKind {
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
        space_evenly: bool,
        column_gap_bits: u32,
        row_gap_bits: u32,
    },
}

#[derive(Default)]
pub(crate) struct FlexLayoutCache {
    inputs: LayoutCache<FlexLayoutKey>,
    child_rects: Vec<Rect>,
}

impl FlexLayoutCache {
    /// The bounds the cached rectangles were computed for, if still valid.
    pub(crate) fn bounds(&self) -> Option<Rect> {
        self.inputs.bounds()
    }

    /// The children's rectangles from the last completed layout, in child order.
    pub(crate) fn child_rects(&self) -> &[Rect] {
        &self.child_rects
    }

    /// Forbid reuse of the cached geometry, keeping its allocations.
    pub(crate) fn invalidate(&mut self) {
        self.inputs.invalidate();
    }
}

struct FlexLayoutKey {
    kind: FlexLayoutKindKey,
    child_flex: Vec<FlexProperties>,
}

pub(crate) fn compute_flex_child_rects<'cache, Message>(
    cache: &'cache mut FlexLayoutCache,
    children: &mut [Box<dyn Widget<Message>>],
    fonts: &FontContext,
    rect: Rect,
    kind: FlexKind,
) -> GuiResult<&'cache [Rect]> {
    let reuse = cache.inputs.reuse(children, fonts, rect, |key, children| {
        flex_layout_key_matches(key, children, kind)
    })?;

    if reuse != LayoutReuse::Recompute {
        // Children cannot access this private cache. Keep its geometry in place
        // while remeasuring, then lend it without allocating a result snapshot.
        reuse.apply(&mut cache.child_rects);
        return Ok(&cache.child_rects);
    }

    let mut tree = TaffyTree::<usize>::new();
    let mut measured_sizes = vec![ChildMeasurement::default(); children.len()];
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

                    match children[index].measure(fonts, available_width) {
                        Ok(measure) => {
                            measured_sizes[index] = ChildMeasurement::new(available_width, measure);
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
        cache.inputs.invalidate();
        return Err(error);
    }

    for index in 0..children.len() {
        if measured_children[index] {
            continue;
        }

        let available_width = rect.width().max(0.0);

        measured_sizes[index] = ChildMeasurement::new(
            available_width,
            children[index].measure(fonts, available_width)?,
        );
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

    let key = FlexLayoutKey {
        kind: flex_layout_kind_key(kind),
        child_flex: children
            .iter()
            .map(|child| child.flex_properties())
            .collect(),
    };

    cache.child_rects = child_rects;
    cache.inputs.publish(rect, key, measured_sizes);

    Ok(&cache.child_rects)
}

fn flex_layout_key_matches<Message>(
    key: &FlexLayoutKey,
    children: &[Box<dyn Widget<Message>>],
    kind: FlexKind,
) -> bool {
    key.kind == flex_layout_kind_key(kind)
        && key.child_flex.len() == children.len()
        && children
            .iter()
            .zip(&key.child_flex)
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
            space_evenly: style.space_evenly,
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
            align_items: vertical_align_to_align_items(vertical_align),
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
            justify_content: if style.space_evenly {
                JustifyContent::SPACE_EVENLY
            } else {
                JustifyContent::START
            },
            align_items: AlignItems::START,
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
