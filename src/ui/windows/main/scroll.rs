//! Converts timer-window wheel input into discrete split-scroll steps.
//!
//! The window supplies native wheel steps or logical pixels and clears the
//! remainder on focus loss. The caller applies whole steps to its layout.

use livesplit_gui::input::{MouseScrollDelta, TouchPhase};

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
    pending: Distance,
}

#[derive(Default)]
enum Distance {
    #[default]
    None,
    Wheel(f64),
    Pixels(f64),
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

        let whole = match *delta {
            MouseScrollDelta::LineDelta { steps: (_, y), .. } if y.is_finite() => {
                let total = match self.pending {
                    Distance::Wheel(previous) => previous + y,
                    _ => y,
                };

                // X11 exposes fractions in f32 and Win32 divides raw wheel
                // units by 120. Their sum can land just short of a complete
                // notch. Snap only at nonzero integers so fine motion around
                // zero keeps accumulating.
                let nearest = total.round();
                let total = if nearest != 0.0 && (nearest - total).abs() <= f64::from(f32::EPSILON)
                {
                    nearest
                } else {
                    total
                };
                self.pending = Distance::Wheel(total.fract());
                total.trunc()
            }
            MouseScrollDelta::PixelDelta(delta) if delta.y.is_finite() => {
                let total = match self.pending {
                    Distance::Pixels(previous) => previous + delta.y,
                    _ => delta.y,
                };
                self.pending = Distance::Pixels(total % PIXELS_PER_STEP);
                (total / PIXELS_PER_STEP).trunc()
            }
            _ => {
                self.clear();
                return 0;
            }
        };

        if phase == TouchPhase::Ended {
            self.clear();
        }

        whole.clamp(
            -f64::from(MAX_STEPS_PER_EVENT),
            f64::from(MAX_STEPS_PER_EVENT),
        ) as i32
    }

    pub fn clear(&mut self) {
        self.pending = Distance::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use livesplit_gui::dpi::PhysicalPosition;

    fn pixels(y: f64) -> MouseScrollDelta {
        MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, y))
    }

    fn wheel(steps: f64) -> MouseScrollDelta {
        // Three lines per notch, a typical Windows preference. The timer
        // should cover the same rows for any configured number of lines.
        MouseScrollDelta::LineDelta {
            lines: (0.0, steps as f32 * 3.0),
            steps: (0.0, steps),
        }
    }

    #[test]
    fn fractional_wheel_packets_scroll_one_split_per_complete_notch() {
        let mut scroll = SplitScroll::default();
        for direction in [-1, 1] {
            for pieces in [1, 4, 120] {
                let packet = wheel(f64::from(direction) / f64::from(pieces));
                for _ in 1..pieces {
                    assert_eq!(scroll.steps(&packet, TouchPhase::Moved), 0);
                }
                assert_eq!(scroll.steps(&packet, TouchPhase::Moved), direction);
            }
            assert_eq!(
                scroll.steps(&wheel(3.0 * f64::from(direction)), TouchPhase::Moved),
                3 * direction
            );
        }
    }

    #[test]
    fn wheel_remainders_follow_direction_and_end_at_input_boundaries() {
        let mut scroll = SplitScroll::default();
        assert_eq!(scroll.steps(&wheel(0.75), TouchPhase::Moved), 0);
        assert_eq!(scroll.steps(&wheel(-1.25), TouchPhase::Moved), 0);
        assert_eq!(scroll.steps(&wheel(-0.5), TouchPhase::Ended), -1);

        for boundary in [
            TouchPhase::Started,
            TouchPhase::Ended,
            TouchPhase::Cancelled,
        ] {
            scroll.steps(&wheel(0.75), TouchPhase::Moved);
            assert_eq!(scroll.steps(&wheel(0.0), boundary), 0);
            assert_eq!(scroll.steps(&wheel(0.25), TouchPhase::Moved), 0);
            scroll.clear();
        }

        scroll.steps(&wheel(0.75), TouchPhase::Moved);
        scroll.clear();
        assert_eq!(scroll.steps(&wheel(0.25), TouchPhase::Moved), 0);
        assert_eq!(scroll.steps(&pixels(55.0), TouchPhase::Moved), 0);
        assert_eq!(scroll.steps(&wheel(0.75), TouchPhase::Moved), 0);
        assert_eq!(scroll.steps(&pixels(1.0), TouchPhase::Moved), 0);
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
            scroll.steps(&MouseScrollDelta::wheel_steps(3.0, 0.0), TouchPhase::Moved),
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

        assert_eq!(scroll.steps(&wheel(-1.0), TouchPhase::Moved), -1);

        assert_eq!(scroll.steps(&pixels(40.0), TouchPhase::Moved), 0);
        assert_eq!(scroll.steps(&pixels(16.0), TouchPhase::Ended), 1);
        assert_eq!(scroll.steps(&pixels(55.0), TouchPhase::Moved), 0);
    }

    #[test]
    fn non_finite_and_extreme_driver_values_cannot_create_unbounded_work() {
        let mut scroll = SplitScroll::default();

        for y in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
            assert_eq!(scroll.steps(&pixels(y), TouchPhase::Moved), 0);
            scroll.steps(&wheel(0.75), TouchPhase::Moved);
            assert_eq!(scroll.steps(&wheel(y), TouchPhase::Moved), 0);
            assert_eq!(scroll.steps(&wheel(0.25), TouchPhase::Moved), 0);
            scroll.clear();
        }

        assert_eq!(
            scroll.steps(&wheel(f64::MAX), TouchPhase::Moved),
            MAX_STEPS_PER_EVENT
        );
        assert_eq!(
            scroll.steps(&wheel(-f64::MAX), TouchPhase::Moved),
            -MAX_STEPS_PER_EVENT
        );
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
