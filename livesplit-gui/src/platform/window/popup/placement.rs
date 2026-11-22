//! Physical placement for backends that position popups in screen coordinates.
//! Callers resolve the anchor and popup at their respective scales and supply the
//! usable monitor area when known. Native positioner protocols do their own fitting.

use crate::host::window::anchor::PopupAnchor;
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
/// popups only slide horizontally: reflecting them across the left edge of
/// their target would detach them from it. Use wide arithmetic for signed desktop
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
    // Measure between rounded edges. At fractional DPI, rounding a height
    // separately can put the popup one physical pixel inside its control.
    let extent = |start: f32, end: f32| {
        let physical = |edge: f32| (f64::from(edge) * owner_scale).round() as i64;
        physical(end).saturating_sub(physical(start)).max(pixel)
    };
    let (x, y, flip_x, flip_y) = match anchor {
        PopupAnchor::Point(_) => (x, y, x + pixel - w, y + pixel - h),
        PopupAnchor::Below(rect) => {
            let left = x + (extent(rect.left, rect.right) - w) / 2;
            (left, y + extent(rect.top, rect.bottom), left, y - h)
        }
        PopupAnchor::BelowStart(rect) => (
            x,
            y + extent(rect.top, rect.bottom),
            x + extent(rect.left, rect.right) - w,
            y - h,
        ),
        PopupAnchor::Beside(rect) => (
            x + extent(rect.left, rect.right),
            y,
            x - w,
            y + extent(rect.top, rect.bottom) - h,
        ),
    };

    let (x, y) = if let Some(area) = area {
        (
            // If a submenu fits on neither side, minimize how much slides
            // back over the parent. Other popups keep their preferred edge.
            if matches!(anchor, PopupAnchor::Beside(_))
                && x + w > i64::from(area.right)
                && x + w - i64::from(area.right) > i64::from(area.left) - flip_x
            {
                fit(flip_x, x, w, area.left, area.right)
            } else {
                fit(x, flip_x, w, area.left, area.right)
            },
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
    use crate::{
        WindowId,
        appearance::theme::Appearance,
        graphics::Rect,
        host::window::anchor::PopupAnchor,
        platform::{
            window::popup::placement::{Area, position},
            windowing::SurfaceRequirements,
        },
        popup::PopupWindow,
        widgets::{TooltipPopupRequest, overlays::source::PopupSourceId},
    };
    use dpi::{PhysicalPosition, PhysicalSize};

    #[test]
    fn tooltip_flips_clear_of_its_target_and_keeps_the_same_gap() {
        let area = Area {
            left: -1000,
            top: 0,
            right: 0,
            bottom: 900,
        };
        let target = Rect::from_xywh(20.0, 24.0, 80.0, 32.0);
        let size = (160.0, 72.0);
        let style = Appearance::Dark.tooltip_style();

        for scale in [1.0, 1.25, 1.5, 2.0] {
            let physical = |value: f32| (f64::from(value) * scale).round() as i32;
            // The bottom case puts the actual widget's lower edge at the
            // work-area boundary. Flipping about a point would cover the row.
            for (origin_y, above) in [
                (area.top, false),
                (area.bottom - physical(target.bottom), true),
            ] {
                let origin = PhysicalPosition::new(-800, origin_y);
                let request = TooltipPopupRequest::new(
                    String::new(),
                    style.clone(),
                    target,
                    size,
                    origin,
                    scale,
                );
                let popup =
                    PopupWindow::tooltip(PopupSourceId::new(), WindowId::from_raw(1), request);
                let spec = popup.spec(SurfaceRequirements::default(), None);
                let local = spec.anchor.logical_position().to_physical::<i32>(scale);
                // Windows resolves the anchor through its owner; X11 uses the
                // screen coordinate captured with the request.
                assert_eq!(
                    spec.screen_position,
                    PhysicalPosition::new(origin.x + local.x, origin.y + local.y)
                );
                let placed = position(
                    spec.screen_position,
                    spec.anchor,
                    scale,
                    spec.logical_size.to_physical(scale),
                    Some(area),
                );
                assert_eq!(
                    placed.x,
                    origin.x + physical(target.center_x() - size.0 / 2.0)
                );
                if above {
                    assert_eq!(
                        placed.y + physical(size.1),
                        origin.y + physical(target.top - style.offset_y)
                    );
                } else {
                    assert_eq!(
                        placed.y,
                        origin.y + physical(target.bottom + style.offset_y)
                    );
                }
            }
        }
    }

    #[test]
    fn submenu_uses_its_own_width_and_flips_vertically_around_the_row() {
        let row = Rect::new(8.0, 10.0, 192.0, 54.0);
        let anchor = PopupAnchor::Beside(row);
        let place = |parent_x, parent_y, width, right| {
            let at = anchor.screen_position(PhysicalPosition::new(parent_x, parent_y), 1.0);
            position(
                at,
                anchor,
                1.0,
                PhysicalSize::new(width, 200),
                Some(Area {
                    left: 1920,
                    top: 0,
                    right,
                    bottom: 768,
                }),
            )
        };
        // Only the narrower child fits to the right. On a bottom-edge flip
        // the child's bottom lines up with the far edge of the padded row.
        assert_eq!(
            place(2400, 700, 200, 2842),
            PhysicalPosition::new(2592, 554)
        );
        assert_eq!(place(2400, 0, 300, 2842), PhysicalPosition::new(2108, 10));
        // Neither side fits: slide from the side with more space.
        assert_eq!(place(2320, 0, 480, 2944).x, 2464);
        assert_eq!(place(2420, 0, 600, 2944).x, 1920);
    }

    #[test]
    fn leading_aligned_fields_clear_the_whole_control_when_flipped() {
        let rect = Rect::from_xywh(12.0, 20.0, 150.0, 32.0);
        let anchor = PopupAnchor::BelowStart(rect);
        let area = Area {
            left: 0,
            top: 0,
            right: 600,
            bottom: 800,
        };
        for (owner, expected) in [
            (PhysicalPosition::new(0, 0), PhysicalPosition::new(18, 78)),
            (
                PhysicalPosition::new(350, 720),
                PhysicalPosition::new(293, 550),
            ),
        ] {
            let at = anchor.screen_position(owner, 1.5);
            assert_eq!(
                position(at, anchor, 1.5, PhysicalSize::new(300, 200), Some(area)),
                expected
            );
        }
    }

    #[test]
    fn centered_editors_clear_both_button_edges_at_the_owner_scale() {
        let area = Area {
            left: -1000,
            top: 0,
            right: 0,
            bottom: 900,
        };
        // A 30-point button with the five-point gutter on both sides.
        let anchor = PopupAnchor::Below(Rect::from_wh(100.0, 40.0));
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
