//! Physical placement for backends that position popups in screen coordinates.
//! Callers resolve the anchor and popup at their respective scales and supply the
//! usable monitor area when known. Native positioner protocols do their own fitting.

use crate::platform::windowing::PopupAnchor;
use dpi::{PhysicalPosition, PhysicalSize};

/// Usable monitor bounds in signed physical screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Area {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

/// Flip across the anchor first, then slide into the work area. Centered
/// editors only slide horizontally: reflecting them across the left edge of
/// the button would detach them from it. Use wide arithmetic for signed desktop
/// coordinates, including monitors to the left of or above the primary one.
pub(crate) fn position(
    at: PhysicalPosition<i32>,
    anchor: PopupAnchor,
    owner_scale: f64,
    size: PhysicalSize<u32>,
    area: Option<Area>,
) -> PhysicalPosition<i32> {
    let (x, y) = (i64::from(at.x), i64::from(at.y));
    let (w, h) = (i64::from(size.width), i64::from(size.height));
    let pixel = (owner_scale.round() as i64).max(1);
    let (x, y, flip_x, flip_y) = match anchor {
        PopupAnchor::Point => (x, y, x + pixel - w, y + pixel - h),
        PopupAnchor::After { span } => (
            x,
            y,
            x - (span * owner_scale).round() as i64 - w,
            y + pixel - h,
        ),
        PopupAnchor::Below { size } => {
            let control = size.to_physical::<u32>(owner_scale);
            let left = x + (i64::from(control.width) - w) / 2;
            (left, y + i64::from(control.height), left, y - h)
        }
    };

    let (x, y) = if let Some(area) = area {
        (
            fit(x, flip_x, w, area.left, area.right),
            fit(y, flip_y, h, area.top, area.bottom),
        )
    } else {
        (x, y)
    };
    let coordinate = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    PhysicalPosition::new(coordinate(x), coordinate(y))
}

fn fit(origin: i64, flipped: i64, extent: i64, low: i32, high: i32) -> i64 {
    let low = i64::from(low);
    let last = i64::from(high) - extent;
    if (low..=last).contains(&origin) {
        origin
    } else if (low..=last).contains(&flipped) {
        flipped
    } else {
        origin.clamp(low, last.max(low))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dpi::LogicalSize;

    #[test]
    fn centered_editors_clear_both_button_edges_at_the_owner_scale() {
        let area = Area {
            left: -1000,
            top: 0,
            right: 0,
            bottom: 900,
        };
        // A 30-point button with the five-point gutter on both sides.
        let anchor = PopupAnchor::Below {
            size: LogicalSize::new(100.0, 40.0),
        };
        let place = |x, y| {
            position(
                PhysicalPosition::new(x, y),
                anchor,
                1.5,
                PhysicalSize::new(350, 400),
                Some(area),
            )
        };
        assert_eq!(place(-500, 100), PhysicalPosition::new(-600, 160));
        assert_eq!(place(-500, 700), PhysicalPosition::new(-600, 300));
        assert_eq!(place(-150, 700), PhysicalPosition::new(-350, 300));
    }
}
