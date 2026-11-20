//! Logical positioning and hit testing shared by popup content.
//!
//! Callers must provide the rectangle and point in the same coordinate system;
//! the backend resolves native coordinates and display work-area constraints.

use crate::graphics::{Point, Rect};

pub(crate) fn rect_contains(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}

/// Expand the anchor vertically so a native flip preserves the same clearance
/// from the button on either side. Keep its full width for horizontal centering.
pub(crate) fn editor_anchor(button: Rect) -> Rect {
    // Logical pixels between a settings button and its popup.
    const EDITOR_GAP: f32 = 5.0;
    Rect::new(
        button.left,
        button.top - EDITOR_GAP,
        button.right,
        button.bottom + EDITOR_GAP,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_anchor_preserves_both_edges_and_equal_vertical_clearance() {
        let button = Rect::new(-16.75, 23.5, 35.0, 51.5);
        assert_eq!(editor_anchor(button), Rect::new(-16.75, 18.5, 35.0, 56.5));
    }
}
