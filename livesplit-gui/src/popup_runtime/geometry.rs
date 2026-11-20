//! Logical positioning and hit testing shared by popup content.
//!
//! Callers must provide the rectangle and point in the same coordinate system;
//! the backend resolves native coordinates and display work-area constraints.

use crate::{
    graphics::{Point, Rect},
    platform::windowing::PopupAnchor,
};
use dpi::PhysicalPosition;

pub(crate) fn rect_contains(rect: Rect, point: Point) -> bool {
    point.x >= rect.left && point.x <= rect.right && point.y >= rect.top && point.y <= rect.bottom
}

/// The same padded target in owner-local logical coordinates and at its
/// physical screen origin. Positioners use the former; X11 needs the latter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RectAnchor {
    pub(crate) rect: Rect,
    pub(crate) screen_position: PhysicalPosition<i32>,
}

impl RectAnchor {
    /// Preserve both target edges so a vertical flip keeps the requested
    /// clearance. The backend centers the popup after choosing its monitor.
    pub(crate) fn new(
        target: Rect,
        gap: f32,
        owner_origin: PhysicalPosition<i32>,
        scale: f64,
    ) -> Self {
        let rect = target.with_outset((0.0, gap));
        Self {
            rect,
            screen_position: PopupAnchor::Below(rect).screen_position(owner_origin, scale),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangular_anchors_keep_both_edges_and_scale_their_screen_origin() {
        let target = Rect::new(-16.75, 2.5, 35.0, 30.5);
        let origin = PhysicalPosition::new(-800, 150);
        for scale in [1.0, 1.25, 2.0] {
            for gap in [0.0, 5.0, 8.0] {
                let anchor = RectAnchor::new(target, gap, origin, scale);
                assert_eq!(anchor.rect, Rect::new(-16.75, 2.5 - gap, 35.0, 30.5 + gap));
                assert_eq!(
                    anchor.screen_position,
                    PhysicalPosition::new(
                        origin.x + (-16.75 * scale).round() as i32,
                        origin.y + (f64::from(2.5 - gap) * scale).round() as i32,
                    )
                );
            }
        }
    }
}
