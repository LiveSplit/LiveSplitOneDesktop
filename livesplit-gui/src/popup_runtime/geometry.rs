//! Logical positioning and hit testing shared by popup content.
//!
//! Callers must provide the rectangle and point in the same coordinate system;
//! the backend resolves native coordinates and display work-area constraints.

use crate::graphics::{Point, Rect};

pub(crate) fn rect_contains(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}

/// Leave the same five logical pixels between each editor and its trigger.
/// The backend may still move the requested origin to fit the work area.
pub(crate) fn editor_origin(anchor: Rect, width: f32) -> Point {
    const EDITOR_GAP: f32 = 5.0;
    Point::new(anchor.center_x() - width * 0.5, anchor.bottom + EDITOR_GAP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editors_center_on_the_trigger_with_the_color_picker_gutter() {
        for width in [19.5, 380.0] {
            let button = Rect::from_xywh(-16.75, 23.5, 35.0, 28.0);
            let origin = editor_origin(button, width);
            assert_eq!(origin.x + width * 0.5, button.center_x());
            assert_eq!(origin.y, button.bottom + 5.0);
        }
    }
}
