//! Converts timer-window wheel input into discrete split-scroll steps.
//!
//! This state owns only fractional pixels, not layout mutation or native input.
//! Callers supply logical pixels and reset it on focus loss. Line wheels retain
//! the timer's existing one-row-per-event behavior; trackpad event frequency must
//! not determine how far a swipe scrolls.

use livesplit_gui::winit::event::{MouseScrollDelta, TouchPhase};

// Logical pixels of trackpad movement per split step. This is the timer's own
// step distance, independent of the GUI's wheel line distance, which follows
// each platform's browser conventions for continuous scroll areas. It does not
// depend on physical DPI or the current timer layout's font size.
const PIXELS_PER_STEP: f64 = 56.0;
// Bound work if a driver reports a corrupt or extreme delta. Ordinary gestures
// cross far fewer than 128 rows in a single event, even during momentum.
const MAX_STEPS_PER_EVENT: i32 = 128;

#[derive(Default)]
pub struct SplitScroll {
    pixels: f64,
}

impl SplitScroll {
    /// Positive steps scroll up. Terminal phases discard any incomplete step so
    /// a later gesture cannot inherit a partial movement from an earlier swipe.
    pub fn steps(&mut self, delta: &MouseScrollDelta, phase: TouchPhase) -> i32 {
        if matches!(phase, TouchPhase::Started | TouchPhase::Cancelled) {
            self.clear();
        }

        if phase == TouchPhase::Cancelled {
            return 0;
        }

        let steps = match delta {
            MouseScrollDelta::LineDelta(_, y) => {
                self.clear();

                if *y > 0.0 && y.is_finite() {
                    1
                } else if *y < 0.0 && y.is_finite() {
                    -1
                } else {
                    0
                }
            }
            MouseScrollDelta::PixelDelta(delta) if delta.y.is_finite() => {
                self.pixels += delta.y;
                let whole_steps = (self.pixels / PIXELS_PER_STEP).trunc();
                self.pixels %= PIXELS_PER_STEP;
                whole_steps.clamp(
                    -f64::from(MAX_STEPS_PER_EVENT),
                    f64::from(MAX_STEPS_PER_EVENT),
                ) as i32
            }
            _ => {
                self.clear();
                0
            }
        };

        if phase == TouchPhase::Ended {
            self.clear();
        }

        steps
    }

    pub fn clear(&mut self) {
        self.pixels = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use livesplit_gui::winit::dpi::PhysicalPosition;

    fn pixels(y: f64) -> MouseScrollDelta {
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, y))
    }

    #[test]
    fn pixel_distance_not_event_count_decides_the_number_of_steps() {
        for pieces in [1, 4, 56, 224] {
            let mut scroll = SplitScroll::default();
            let mut total = 0;

            for _ in 0..pieces {
                total += scroll.steps(&pixels(224.0 / f64::from(pieces)), TouchPhase::Moved);
            }

            assert_eq!(total, 4);
            assert_eq!(scroll.steps(&pixels(-112.0), TouchPhase::Moved), -2);
        }
    }

    #[test]
    fn reversals_cancel_partial_distance_and_horizontal_wheels_do_nothing() {
        let mut scroll = SplitScroll::default();
        assert_eq!(scroll.steps(&pixels(40.0), TouchPhase::Started), 0);
        assert_eq!(scroll.steps(&pixels(-20.0), TouchPhase::Moved), 0);
        assert_eq!(scroll.steps(&pixels(36.0), TouchPhase::Moved), 1);
        assert_eq!(scroll.steps(&pixels(0.0), TouchPhase::Moved), 0);

        assert_eq!(
            scroll.steps(&MouseScrollDelta::LineDelta(3.0, 0.0), TouchPhase::Moved),
            0
        );
    }

    #[test]
    fn terminal_events_focus_loss_and_line_wheels_clear_partial_pixels() {
        for boundary in [
            TouchPhase::Ended,
            TouchPhase::Cancelled,
            TouchPhase::Started,
        ] {
            let mut scroll = SplitScroll::default();
            scroll.steps(&pixels(40.0), TouchPhase::Moved);
            assert_eq!(scroll.steps(&pixels(0.0), boundary), 0);
            assert_eq!(scroll.steps(&pixels(16.0), TouchPhase::Moved), 0);
        }

        let mut scroll = SplitScroll::default();
        scroll.steps(&pixels(40.0), TouchPhase::Moved);
        scroll.clear();
        assert_eq!(scroll.steps(&pixels(16.0), TouchPhase::Moved), 0);

        assert_eq!(
            scroll.steps(&MouseScrollDelta::LineDelta(0.0, -3.0), TouchPhase::Moved),
            -1
        );

        assert_eq!(scroll.steps(&pixels(40.0), TouchPhase::Moved), 0);
        assert_eq!(scroll.steps(&pixels(16.0), TouchPhase::Ended), 1);
        assert_eq!(scroll.steps(&pixels(55.0), TouchPhase::Moved), 0);
    }

    #[test]
    fn non_finite_and_extreme_driver_values_cannot_create_unbounded_work() {
        let mut scroll = SplitScroll::default();

        for y in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            assert_eq!(scroll.steps(&pixels(y), TouchPhase::Moved), 0);
        }

        assert_eq!(
            scroll.steps(&pixels(f64::MAX), TouchPhase::Moved),
            MAX_STEPS_PER_EVENT
        );

        assert_eq!(
            scroll.steps(&pixels(-f64::MAX), TouchPhase::Moved),
            -MAX_STEPS_PER_EVENT
        );

        assert_eq!(scroll.steps(&pixels(0.0), TouchPhase::Moved), 0);
    }
}
