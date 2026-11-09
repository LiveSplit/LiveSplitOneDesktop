//! Small rectangle and measurement helpers shared by widget chrome, containers
//! and both layout engines.
//!
//! The comparison helpers preserve exact floating-point representations,
//! distinguishing signed zero and different NaN payloads. Callers remain responsible
//! for checking every other layout input.

use crate::{
    graphics::{Point, Rect},
    widgets::{Insets, Measure},
};

/// Intersect final visible clips, representing disjoint/empty views explicitly.
/// This is geometry only and does not allocate or query child widgets.
pub(crate) fn clipped_rect(mut rect: Rect, viewport: Rect) -> Rect {
    if !rect.intersect(viewport) {
        rect = Rect::new_empty();
    }

    rect
}

pub(crate) fn rect_contains(rect: Rect, point: Point, hit_slop: f32) -> bool {
    point.x >= rect.left - hit_slop
        && point.x <= rect.right + hit_slop
        && point.y >= rect.top - hit_slop
        && point.y <= rect.bottom + hit_slop
}

pub(crate) fn rect_matches(left: Rect, right: Rect) -> bool {
    left.left.to_bits() == right.left.to_bits()
        && left.top.to_bits() == right.top.to_bits()
        && left.right.to_bits() == right.right.to_bits()
        && left.bottom.to_bits() == right.bottom.to_bits()
}

pub(crate) fn widget_measure_matches(left: Measure, right: Measure) -> bool {
    left.width.to_bits() == right.width.to_bits() && left.height.to_bits() == right.height.to_bits()
}

pub(crate) fn inset_rect(rect: Rect, insets: Insets) -> Rect {
    Rect::from_xywh(
        rect.left + insets.left,
        rect.top + insets.top,
        (rect.width() - insets.left - insets.right).max(0.0),
        (rect.height() - insets.top - insets.bottom).max(0.0),
    )
}
