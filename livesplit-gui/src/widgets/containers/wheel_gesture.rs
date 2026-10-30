//! Retains a scroll area's hit-test decision across a native wheel gesture.
//!
//! Containers supply their own target (including an outside target); this state
//! owns neither geometry nor scrolling. Every boundary must reach the state,
//! even when the pointer is outside. Phase-less wheels arrive as `Moved` and
//! keep using current hit testing instead of acquiring an indefinite capture.

use winit::event::TouchPhase;

pub(crate) struct WheelGesture<T> {
    target: Option<T>,
}

impl<T> Default for WheelGesture<T> {
    fn default() -> Self {
        Self { target: None }
    }
}

impl<T: Copy> WheelGesture<T> {
    /// Return the initial target through the final delta, then release it.
    /// Cancellation discards its delta. A new start always replaces old state,
    /// so a lost native end cannot capture subsequent gestures forever.
    pub(crate) fn route(&mut self, phase: TouchPhase, hit: T) -> Option<T> {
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

    /// Native focus loss ends capture even if teardown drops the final event.
    pub(crate) fn clear(&mut self) {
        self.target = None;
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
