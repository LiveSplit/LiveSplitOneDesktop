//! Retains a scroll area's hit-test decision across a native wheel gesture.
//!
//! Containers supply a hit target, a child's wheel result and their scroll
//! ranges. This state owns targeting across packets. The viewport applies
//! the distance only when it wins the input. Every boundary must reach it,
//! even when the pointer is outside. Phase-less wheels arrive as `Moved` and
//! keep using current hit testing instead of acquiring an indefinite capture.

use crate::{
    interaction::events::{MouseScrollDelta, TouchPhase},
    widgets::Update,
};

#[derive(Clone, Copy)]
enum Owner {
    Child,
    Here,
    Ancestor,
}

pub(crate) struct WheelGesture<T> {
    target: Option<T>,
    // A stationary start fixes the hit target but cannot yet tell a horizontal
    // swipe over a wide table from a vertical swipe intended for its parent.
    owner: Option<Owner>,
}

impl<T> Default for WheelGesture<T> {
    fn default() -> Self {
        Self {
            target: None,
            owner: None,
        }
    }
}

impl<T: Copy> WheelGesture<T> {
    /// Return the initial target through the final delta, then release it.
    /// Cancellation discards its delta. A new start always replaces old state,
    /// so a lost native end cannot capture subsequent gestures forever.
    pub(crate) fn route(&mut self, phase: TouchPhase, hit: T) -> Option<T> {
        if self.target.is_none() || phase == TouchPhase::Started {
            self.owner = None;
        }

        match phase {
            TouchPhase::Started => {
                self.target = Some(hit);
                Some(hit)
            }
            TouchPhase::Moved => Some(self.target.unwrap_or(hit)),
            TouchPhase::Ended => Some(self.target.take().unwrap_or(hit)),
            TouchPhase::Cancelled => {
                self.clear();
                None
            }
        }
    }

    /// After the hit child has handled the event, decide who scrolls. A range
    /// on the initial movement's dominant axis is enough to own it even at
    /// either end. Keep that decision through the final delta, including when
    /// the pointer, the dominant axis or the child's layout changes mid-swipe.
    pub(crate) fn claim<Message>(
        &mut self,
        delta: &MouseScrollDelta,
        max_x: f32,
        max_y: f32,
        update: &mut Update<Message>,
    ) -> bool {
        let (x, y) = match *delta {
            MouseScrollDelta::LineDelta { lines: (x, y), .. } => (f64::from(x), f64::from(y)),
            MouseScrollDelta::PixelDelta(pixels) => (pixels.x, pixels.y),
        };
        // A stationary start latches the hit region only. Later stationary
        // packets retain ownership without changing an offset or a glide.
        if x == 0.0 && y == 0.0 {
            update.wheel_consumed |= matches!(self.owner, Some(Owner::Here | Owner::Child));
            return false;
        }

        let child_consumed = update.wheel_consumed;
        let owner = self.owner.unwrap_or_else(|| {
            let range = if x.abs() > y.abs() { max_x } else { max_y };
            if child_consumed {
                Owner::Child
            } else if range > 0.0 {
                Owner::Here
            } else {
                Owner::Ancestor
            }
        });

        if self.target.is_some() {
            self.owner = Some(owner);
        }

        update.wheel_consumed |= !matches!(owner, Owner::Ancestor);
        !child_consumed && matches!(owner, Owner::Here)
    }

    /// Native focus loss ends capture even if teardown drops the final event.
    pub(crate) fn clear(&mut self) {
        self.target = None;
        self.owner = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_and_outside_targets_survive_motion_until_the_final_delta() {
        for initial in [false, true] {
            let mut gesture = WheelGesture::default();
            assert_eq!(gesture.route(TouchPhase::Started, initial), Some(initial));
            assert_eq!(gesture.route(TouchPhase::Moved, !initial), Some(initial));
            assert_eq!(gesture.route(TouchPhase::Ended, !initial), Some(initial));
            assert_eq!(gesture.route(TouchPhase::Moved, !initial), Some(!initial));
        }
    }

    #[test]
    fn cancellation_focus_loss_and_a_new_start_release_the_old_target() {
        let mut gesture = WheelGesture::default();
        gesture.route(TouchPhase::Started, true);
        assert_eq!(gesture.route(TouchPhase::Cancelled, false), None);
        assert_eq!(gesture.route(TouchPhase::Moved, false), Some(false));
        gesture.route(TouchPhase::Started, true);
        gesture.clear();
        assert_eq!(gesture.route(TouchPhase::Moved, false), Some(false));
        gesture.route(TouchPhase::Started, true);
        assert_eq!(gesture.route(TouchPhase::Started, false), Some(false));
        assert_eq!(gesture.route(TouchPhase::Moved, true), Some(false));
    }

    #[test]
    fn wheels_without_boundaries_keep_following_the_pointer() {
        let mut gesture = WheelGesture::default();

        for hit in [true, false, true] {
            assert_eq!(gesture.route(TouchPhase::Moved, hit), Some(hit));
        }
    }
}
