//! Inclusive popup-local rectangle hit testing shared by popup content.
//!
//! Callers must provide the rectangle and point in the same coordinate system;
//! native-to-logical coordinate conversion and layout policy belong elsewhere.

use crate::graphics::{Point, Rect};

pub(crate) fn rect_contains(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}
