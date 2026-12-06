//! Pointer bookkeeping that ordinary windows and popups share.
//!
//! Motion, leave and button events update the receiving surface's own state:
//! the cached logical cursor position, its label tooltip and, for buttons, the
//! backend's button interpretation. Wheel deltas only need its scale factor.
//! This module owns those steps and the conversion from physical to logical
//! units. It does not dispatch the event: the runner delivers it to the
//! window's content or to the popup, whose effects, redraws and cursor updates
//! differ between the two.

use crate::{
    graphics::Point,
    interaction::events::{ElementState, MouseButton, MouseScrollDelta},
    runtime::application::windows::state::WindowState,
};
use dpi::PhysicalPosition;

impl WindowState {
    /// Record that the pointer moved to the physical `position` on this
    /// surface, and return that position in logical units.
    pub(crate) fn pointer_moved(&mut self, position: PhysicalPosition<f64>) -> Point {
        let position = logical_position(position, self.scale_factor);
        self.current_cursor_position = Some(position);
        self.label_tooltip.pointer_moved();
        position
    }

    /// Record that the pointer left this surface.
    pub(crate) fn pointer_left(&mut self) {
        self.current_cursor_position = None;
        self.label_tooltip.leave();
    }

    /// Record a button event at the physical `position`. Returns the position
    /// in logical units and the button as the backend interprets it.
    pub(crate) fn pointer_button(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: PhysicalPosition<f64>,
    ) -> (Point, MouseButton) {
        // Wayland may clear hover state with `PointerLeft` during
        // compositor-managed operations such as server-side window moves, but
        // the next button press still carries valid surface-local
        // coordinates. Cache the position the button event carries, so a
        // click right after such a move ("move the window, then right click")
        // does not need a motion event first.
        let position = logical_position(position, self.scale_factor);
        self.current_cursor_position = Some(position);
        self.label_tooltip.suspend();
        (position, self.mouse_button(state, button))
    }

    /// `delta` in this surface's logical units.
    pub(crate) fn logical_wheel_delta(&self, delta: MouseScrollDelta) -> MouseScrollDelta {
        logical_wheel_delta(delta, self.scale_factor)
    }
}

fn logical_position(position: PhysicalPosition<f64>, scale_factor: f64) -> Point {
    Point::new(
        position.x as f32 / scale_factor as f32,
        position.y as f32 / scale_factor as f32,
    )
}

fn logical_wheel_delta(delta: MouseScrollDelta, scale_factor: f64) -> MouseScrollDelta {
    match delta {
        MouseScrollDelta::PixelDelta(delta) => MouseScrollDelta::PixelDelta(PhysicalPosition::new(
            delta.x / scale_factor,
            delta.y / scale_factor,
        )),
        // Only pixel deltas carry physical coordinates; preserve other units.
        other => other,
    }
}

#[cfg(test)]
mod tests {
    //! Unit conversion of pointer input, without a native window.

    use crate::{
        graphics::Point,
        interaction::events::MouseScrollDelta,
        runtime::application::windows::state::pointer::{logical_position, logical_wheel_delta},
    };
    use dpi::PhysicalPosition;

    #[test]
    fn positions_divide_by_the_scale_factor() {
        assert_eq!(
            logical_position(PhysicalPosition::new(30.0, 45.0), 1.5),
            Point::new(20.0, 30.0)
        );
        assert_eq!(
            logical_position(PhysicalPosition::new(7.0, 9.0), 1.0),
            Point::new(7.0, 9.0)
        );
    }

    #[test]
    fn only_pixel_wheel_deltas_divide_by_the_scale_factor() {
        assert_eq!(
            logical_wheel_delta(
                MouseScrollDelta::PixelDelta(PhysicalPosition::new(30.0, -12.0)),
                2.0
            ),
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(15.0, -6.0))
        );
        let lines = MouseScrollDelta::LineDelta {
            lines: (1.0, -3.0),
            steps: (0.5, -1.5),
        };
        assert_eq!(logical_wheel_delta(lines, 2.0), lines);
    }
}
