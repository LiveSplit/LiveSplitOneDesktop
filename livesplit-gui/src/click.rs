//! Explicit timing and geometry for recognizing repeated pointer presses.
//!
//! Backends supply policy and the runtime converts it to logical input units.
//! Controls retain their own target/press history; this value owns no clock,
//! native query or global state. Both positions must use the same coordinate space.

use skia_safe::{Contains, Point, Rect};
use std::time::Duration;

/// Repeated-click limits in the caller's pointer coordinate space. The interval
/// includes its upper boundary. A rectangle includes its left/top edges and
/// excludes right/bottom; a radius includes its circumference.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClickSettings {
    interval: Duration,
    area: Area,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Area {
    Single,
    Radius(f32),
    Rectangle(Rect),
}

impl ClickSettings {
    /// Disable repeated-click recognition, for surfaces with single-click actions
    /// or input producers that deliberately do not supply a multiple-click policy.
    pub const SINGLE: Self = Self {
        interval: Duration::ZERO,
        area: Area::Single,
    };

    /// Use a circular distance in logical pixels. Reject empty timing, negative
    /// distance and non-finite values instead of accidentally accepting all input.
    pub fn within_radius(interval: Duration, radius: f32) -> Option<Self> {
        (!interval.is_zero() && radius.is_finite() && radius >= 0.0).then_some(Self {
            interval,
            area: Area::Radius(radius),
        })
    }

    /// Use a rectangle of allowed offsets from the preceding press. This keeps
    /// asymmetric pixel boundaries intact after scaling. Reject empty or non-finite
    /// rectangles and empty timing; no native policy is selected here.
    pub fn within_rectangle(interval: Duration, offsets: Rect) -> Option<Self> {
        (!interval.is_zero() && offsets.is_finite() && !offsets.is_empty()).then_some(Self {
            interval,
            area: Area::Rectangle(offsets),
        })
    }

    /// Target identity is the control's responsibility. Out-of-order timestamps
    /// must be rejected by the caller before converting them into an elapsed time.
    pub fn is_repeat(self, elapsed: Duration, previous: Point, current: Point) -> bool {
        if elapsed > self.interval {
            return false;
        }

        let offset = current - previous;

        match self.area {
            Area::Single => false,
            Area::Radius(radius) => {
                let x = f64::from(offset.x);
                let y = f64::from(offset.y);
                x * x + y * y <= f64::from(radius).powi(2)
            }
            Area::Rectangle(rect) => rect.contains(offset),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_and_geometry_boundaries_remain_independent() {
        let interval = Duration::from_millis(700);
        let origin = Point::new(20.0, 30.0);
        let rectangle =
            ClickSettings::within_rectangle(interval, Rect::new(-2.0, -3.0, 2.0, 3.0)).unwrap();
        assert!(rectangle.is_repeat(interval, origin, origin + Point::new(-2.0, -3.0)));
        assert!(!rectangle.is_repeat(interval, origin, origin + Point::new(2.0, 0.0)));
        assert!(!rectangle.is_repeat(interval, origin, origin + Point::new(0.0, 3.0)));
        assert!(!rectangle.is_repeat(interval + Duration::from_nanos(1), origin, origin));

        let radius = ClickSettings::within_radius(interval, 5.0).unwrap();
        assert!(radius.is_repeat(interval, origin, origin + Point::new(3.0, 4.0)));
        assert!(!radius.is_repeat(interval, origin, origin + Point::new(4.0, 4.0)));
        assert!(!ClickSettings::SINGLE.is_repeat(Duration::ZERO, origin, origin));
    }

    #[test]
    fn malformed_limits_and_nonfinite_input_never_match() {
        let interval = Duration::from_secs(1);

        for radius in [-1.0, f32::NAN, f32::INFINITY] {
            assert!(ClickSettings::within_radius(interval, radius).is_none());
        }

        assert!(ClickSettings::within_radius(Duration::ZERO, 1.0).is_none());
        assert!(ClickSettings::within_rectangle(interval, Rect::new_empty()).is_none());
        let settings = ClickSettings::within_radius(interval, 6.0).unwrap();
        assert!(!settings.is_repeat(
            Duration::ZERO,
            Point::new(0.0, 0.0),
            Point::new(f32::NAN, 0.0)
        ));
    }
}
