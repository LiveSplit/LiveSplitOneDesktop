//! Shared popup placement, native roles and opening focus behavior.
//!
//! Callers must provide the rectangle and point in the same coordinate system;
//! the backend resolves native coordinates and display work-area constraints.

use crate::graphics::{Point, Rect};
use dpi::{LogicalPosition, LogicalSize, PhysicalPosition};

/// Native role supplied by content without exposing its concrete implementation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PopupRole {
    PopupMenu,
    Combo,
    Tooltip,
}

/// How the native window will report loss of interaction after opening.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PopupOpeningFocus {
    /// Opening can move keyboard focus out of the owner.
    AwaitOwnerBlur,
    /// The owner may stay focused, so its first blur already matters.
    TrackOwner,
    /// The compositor sends a close request when the popup grab ends.
    NativeGrab,
}

/// Content's logical geometry and focus request before a backend attaches the
/// native parent or chooses the presentation surface. Both coordinate systems
/// describe the same anchor so a backend can choose its supported protocol.
pub(crate) struct PopupPlacement {
    pub(crate) role: PopupRole,
    pub(crate) wants_focus: bool,
    pub(crate) logical_size: LogicalSize<f64>,
    pub(crate) anchor: PopupAnchor,
    pub(crate) screen_position: PhysicalPosition<i32>,
}

/// Owner-relative geometry used to choose the preferred and flipped popup edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PopupAnchor {
    /// A context menu at the click, focused widget center or text caret.
    Point(Point),
    /// Centered chooser or tooltip. Bounds include clearance on both sides.
    Below(Rect),
    /// Leading-aligned dropdown or suggestions attached to a control.
    BelowStart(Rect),
    /// Submenu aligned with a row. Bounds include the intended panel overlap.
    Beside(Rect),
}

impl PopupAnchor {
    /// Whether this places a submenu beside its parent's row. Only such a
    /// menu takes part in submenu focus and Left-arrow dismissal.
    pub(crate) fn is_submenu(self) -> bool {
        matches!(self, Self::Beside(_))
    }

    /// Local origin of the geometry. Both desktop and protocol backends use
    /// the same origin, even when the popup opens at a different edge.
    pub(crate) fn origin(self) -> Point {
        match self {
            Self::Point(point) => point,
            Self::Below(rect) | Self::BelowStart(rect) | Self::Beside(rect) => rect.tl(),
        }
    }

    pub(crate) fn logical_position(self) -> LogicalPosition<f64> {
        let point = self.origin();
        LogicalPosition::new(f64::from(point.x), f64::from(point.y))
    }

    pub(crate) fn screen_position(
        self,
        owner: PhysicalPosition<i32>,
        scale: f64,
    ) -> PhysicalPosition<i32> {
        let offset = self.logical_position().to_physical::<i32>(scale);
        PhysicalPosition::new(
            owner.x.saturating_add(offset.x),
            owner.y.saturating_add(offset.y),
        )
    }
}

/// The same padded target in owner-local logical coordinates and at its
/// physical screen origin. Positioners use the former; X11 needs the latter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RectAnchor {
    pub(crate) rect: Rect,
    pub(crate) screen_position: PhysicalPosition<i32>,
}

impl RectAnchor {
    /// Preserve clearance above and below an editor placed against a settings button.
    pub(crate) fn editor(button: Rect, origin: PhysicalPosition<i32>, scale: f64) -> Self {
        // Logical pixels between a settings button and its editor.
        const EDITOR_GAP: f32 = 5.0;
        Self::new(button, EDITOR_GAP, origin, scale)
    }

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
