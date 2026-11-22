//! macOS wheel policy. Scroll areas scroll through AppKit (`platform::scroll`),
//! so only consumers outside them (such as popup lists) use these values.

use crate::interaction::events::MouseScrollDelta;

/// Logical pixels per wheel line, chosen for this application's row heights.
pub(crate) const LINE_DISTANCE: f32 = 56.0;

/// No glide: AppKit animates its own scrolling, and other consumers step.
pub(crate) const GLIDES: bool = false;

/// AppKit supplies scroll distance for a coarse wheel, without its rotation.
/// Keep one discrete step per moving axis per event. Precise devices take
/// winit's pixel path and keep their full distance.
pub(crate) fn from_winit_lines(x: f32, y: f32) -> MouseScrollDelta {
    let step = |distance: f32| {
        if distance.is_finite() && distance != 0.0 {
            f64::from(distance.signum())
        } else {
            f64::from(distance)
        }
    };

    MouseScrollDelta::LineDelta {
        lines: (x, y),
        steps: (step(x), step(y)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coarse_wheel_distance_preserves_one_discrete_step_per_moving_axis() {
        for (x, y, steps) in [(0.0, -3.0, (0.0, -1.0)), (-0.5, 2.0, (-1.0, 1.0))] {
            assert_eq!(
                from_winit_lines(x, y),
                MouseScrollDelta::LineDelta {
                    lines: (x, y),
                    steps
                }
            );
        }
    }
}
