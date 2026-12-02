//! Animated wheel and keyboard scrolling on one axis. The caller supplies
//! clamped bounds, motion policy and frame times. No clock or window is owned here.
//!
//! Chromium uses the same ease-in-out curve for wheel and keyboard scrolling.
//! Wheel duration decreases with distance. Keyboard duration is constant, so a
//! line or a whole page takes the same time from rest. Both accumulate input
//! against the desired destination and retain velocity when retargeted mid-flight.
//! See cc/animation/scroll_offset_animation_curve{,_factory}.cc.
//!
//! Each input queues a bounded target for the next frame. Thumb drags, direct
//! manipulation and caret/focus reveals cancel it so it cannot undo them.

use crate::interaction::scroll::Target;
use std::time::{Duration, Instant};

/// Chrome's ease-in-out control points for user scroll animations.
const EASE_IN_OUT: CubicBezier = CubicBezier::new(0.42, 0.0, 0.58, 1.0);

/// Chrome's "inverse delta" duration, in 60 Hz frames: 12 frames (200 ms) up
/// to 120 pixels, falling linearly to 6 frames (100 ms) at 480 pixels and
/// beyond, so large jumps do not drag on.
const INVERSE_DELTA_RAMP_START: f32 = 120.0;
const INVERSE_DELTA_RAMP_END: f32 = 480.0;
const INVERSE_DELTA_MIN_FRAMES: f32 = 6.0;
const INVERSE_DELTA_MAX_FRAMES: f32 = 12.0;
const FRAMES_PER_SECOND: f32 = 60.0;

/// Chromium uses nine nominal 60 Hz frames for keyboard scrolling from rest,
/// independent of the display refresh rate or the number of pixels in a page.
const KEYBOARD_DURATION: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Timing {
    #[default]
    Wheel,
    Keyboard,
}

/// A retargeted glide lasts at most this many times the remaining distance
/// divided by the current speed, so it never slows down sharply.
const VELOCITY_DURATION_FACTOR: f32 = 2.5;

/// Chrome's bound on the initial slope of a retargeted curve.
const MAX_INITIAL_SLOPE: f32 = 1000.0;

/// Distances and durations below this (pixels or seconds) count as none.
const EPSILON: f32 = 0.01;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Glide {
    // The target input set since the last frame, in logical pixels,
    // already clamped to the document when each event arrived.
    pending: Option<f32>,
    motion: Option<Motion>,
    timing: Timing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Motion {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
    curve: CubicBezier,
}

impl Motion {
    /// Normalized time of `now` within the motion, in `0..=1`.
    fn progress(&self, now: Instant) -> f32 {
        if self.duration.is_zero() {
            return 1.0;
        }
        let elapsed = now.saturating_duration_since(self.start);
        (elapsed.as_secs_f32() / self.duration.as_secs_f32()).min(1.0)
    }

    fn value(&self, now: Instant) -> f32 {
        let progress = self.progress(now);
        if progress >= 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * self.curve.value(progress)
    }

    /// Current speed in pixels per second, signed like the motion.
    fn velocity(&self, now: Instant) -> f32 {
        if self.duration.is_zero() || self.progress(now) >= 1.0 {
            return 0.0;
        }
        self.curve.slope(self.progress(now)) * (self.to - self.from) / self.duration.as_secs_f32()
    }
}

impl Glide {
    /// Queue a wheel event's offset change (positive toward the end of the
    /// document). `current` is the content's offset and `max` the largest
    /// valid one. The new target extends the latest one (queued or running)
    /// and is clamped to the document right away, per event. It starts or
    /// retargets the glide on the next frame. Returns whether a new target
    /// needs a frame. A notch into a bound still belongs to this viewport.
    pub(crate) fn push(&mut self, distance: f32, current: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let previous = self.target(current);
        let base = previous.clamp(0.0, max);
        let target = (base + distance).clamp(0.0, max);
        self.queue(previous, target, Timing::Wheel)
    }

    /// Like Blink's ScrollAnimator::ComputeDeltaToConsume, measure from the
    /// desired end. An unchanged target leaves a repeat free to scroll the
    /// parent, including before the inner animation has finished.
    pub(crate) fn keyboard(&mut self, step: Target, current: f32, max: f32, page: f32) -> bool {
        let previous = self.target(current);
        let target = step.offset(previous.clamp(0.0, max), max, page);
        if self.motion.is_none() && target == current {
            // Opposite keys before the first frame can cancel exactly. Consume
            // that reversal without scheduling an animation from here to here.
            self.pending = None;
            return target != previous;
        }
        self.queue(previous, target, Timing::Keyboard)
    }

    fn target(&self, current: f32) -> f32 {
        self.pending
            .or(self.motion.map(|motion| motion.to))
            .unwrap_or(current)
    }

    fn queue(&mut self, previous: f32, target: f32, timing: Timing) -> bool {
        if target == previous {
            return false;
        }

        self.timing = timing;
        self.pending = Some(target);
        true
    }

    /// Stop gliding where the content is, dropping any queued distance.
    pub(crate) fn cancel(&mut self) {
        *self = Self::default();
    }

    /// Whether frames are needed to continue or start the glide.
    pub(crate) fn is_active(&self) -> bool {
        self.pending.is_some() || self.motion.is_some()
    }

    /// Advance to the frame at `now`. `current` is the content's offset and
    /// `max` the largest valid one. Returns the offset to show, or None when
    /// nothing glides. Targets are clamped to `0..=max`, so a glide never
    /// pushes content past its bounds.
    pub(crate) fn advance(&mut self, now: Instant, current: f32, max: f32) -> Option<f32> {
        let max = max.max(0.0);

        // The document may have shrunk since the glide started. Continue from
        // inside the new bounds first: a target beyond them is pulled in, so
        // a notch queued against them is measured from where the content can
        // actually go, and a position beyond them (which the container shows
        // clamped) restarts from the bound, so the stale curve never shows
        // again if the document grows back.
        if let Some(motion) = self.motion {
            let target = motion.to.clamp(0.0, max);
            if target != motion.to || !(0.0..=max).contains(&motion.value(now)) {
                self.motion = None;
                self.retarget(now, motion.value(now).clamp(0.0, max), max, target);
            }
        }

        // Bounds may also have changed since the target was queued.
        if let Some(target) = self.pending.take() {
            self.retarget(now, current, max, target.clamp(0.0, max));
        }

        let motion = self.motion?;
        let value = motion.value(now);
        if motion.progress(now) >= 1.0 {
            self.motion = None;
        }
        Some(value)
    }

    /// Aim at `target` from the frame at `now`, as Chrome's `UpdateTarget`
    /// does: a running glide continues from its current position with its
    /// current velocity; a new one starts at rest from `current`. An unchanged
    /// target keeps the running segment, as Chrome does, so repeated notches
    /// against a bound do not drag the glide out. A position outside
    /// `0..=max` continues from the bound, at rest.
    fn retarget(&mut self, now: Instant, current: f32, max: f32, target: f32) {
        if let Some(motion) = self.motion
            && (motion.to - target).abs() < EPSILON
        {
            return;
        }

        let (from, velocity) = self.motion.map_or((current, 0.0), |motion| {
            (motion.value(now), motion.velocity(now))
        });
        let (from, velocity) = if (0.0..=max).contains(&from) {
            (from, velocity)
        } else {
            (from.clamp(0.0, max), 0.0)
        };
        let delta = target - from;
        if delta.abs() < EPSILON {
            self.motion = Some(Motion {
                from,
                to: target,
                start: now,
                duration: Duration::ZERO,
                curve: EASE_IN_OUT,
            });
            return;
        }

        let duration = match self.timing {
            Timing::Wheel => segment_duration(delta),
            Timing::Keyboard => KEYBOARD_DURATION,
        }
        .min(velocity_bound(velocity, delta));
        if duration.as_secs_f32() < EPSILON {
            self.motion = Some(Motion {
                from,
                to: target,
                start: now,
                duration: Duration::ZERO,
                curve: EASE_IN_OUT,
            });
            return;
        }

        // Scale the first control point so the new curve starts at the
        // current speed (zero for a glide from rest).
        let slope = (velocity * duration.as_secs_f32() / delta)
            .clamp(-MAX_INITIAL_SLOPE, MAX_INITIAL_SLOPE);
        self.motion = Some(Motion {
            from,
            to: target,
            start: now,
            duration,
            curve: CubicBezier::new(
                EASE_IN_OUT.x1,
                EASE_IN_OUT.x1 * slope,
                EASE_IN_OUT.x2,
                EASE_IN_OUT.y2,
            ),
        });
    }
}

/// Chrome's inverse-delta duration for gliding `delta` pixels.
fn segment_duration(delta: f32) -> Duration {
    let slope = (INVERSE_DELTA_MIN_FRAMES - INVERSE_DELTA_MAX_FRAMES)
        / (INVERSE_DELTA_RAMP_END - INVERSE_DELTA_RAMP_START);
    let offset = INVERSE_DELTA_MAX_FRAMES - INVERSE_DELTA_RAMP_START * slope;
    let frames =
        (offset + delta.abs() * slope).clamp(INVERSE_DELTA_MIN_FRAMES, INVERSE_DELTA_MAX_FRAMES);
    Duration::from_secs_f32(frames / FRAMES_PER_SECOND)
}

/// The longest a retargeted glide may take at `velocity`, or unbounded when it
/// is at rest or moving away from the new target.
fn velocity_bound(velocity: f32, delta: f32) -> Duration {
    if velocity.abs() < EPSILON {
        return Duration::MAX;
    }
    let bound = delta / velocity * VELOCITY_DURATION_FACTOR;
    if bound < 0.0 {
        Duration::MAX
    } else {
        Duration::from_secs_f32(bound)
    }
}

/// A CSS-style cubic Bézier timing function from (0, 0) to (1, 1).
#[derive(Clone, Copy, Debug, PartialEq)]
struct CubicBezier {
    x1: f32,
    x2: f32,
    y2: f32,
    // Polynomial coefficients of x(t) and y(t).
    ax: f32,
    bx: f32,
    cx: f32,
    ay: f32,
    by: f32,
    cy: f32,
}

/// Newton iterations before falling back to bisection, and the accuracy in x
/// at which either stops; ample for sub-pixel scroll positions.
const BEZIER_NEWTON_ITERATIONS: usize = 8;
const BEZIER_BISECTION_ITERATIONS: usize = 32;
const BEZIER_ACCURACY: f32 = 1e-6;

impl CubicBezier {
    const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        let cx = 3.0 * x1;
        let bx = 3.0 * (x2 - x1) - cx;
        let ax = 1.0 - cx - bx;
        let cy = 3.0 * y1;
        let by = 3.0 * (y2 - y1) - cy;
        let ay = 1.0 - cy - by;
        Self {
            x1,
            x2,
            y2,
            ax,
            bx,
            cx,
            ay,
            by,
            cy,
        }
    }

    fn sample_x(&self, t: f32) -> f32 {
        ((self.ax * t + self.bx) * t + self.cx) * t
    }

    fn sample_y(&self, t: f32) -> f32 {
        ((self.ay * t + self.by) * t + self.cy) * t
    }

    fn derivative_x(&self, t: f32) -> f32 {
        (3.0 * self.ax * t + 2.0 * self.bx) * t + self.cx
    }

    fn derivative_y(&self, t: f32) -> f32 {
        (3.0 * self.ay * t + 2.0 * self.by) * t + self.cy
    }

    /// The curve parameter whose x is `x`.
    fn solve(&self, x: f32) -> f32 {
        let mut t = x;
        for _ in 0..BEZIER_NEWTON_ITERATIONS {
            let error = self.sample_x(t) - x;
            if error.abs() < BEZIER_ACCURACY {
                return t;
            }
            let derivative = self.derivative_x(t);
            if derivative.abs() < BEZIER_ACCURACY {
                break;
            }
            t -= error / derivative;
        }

        let (mut low, mut high) = (0.0, 1.0);
        t = x.clamp(low, high);
        for _ in 0..BEZIER_BISECTION_ITERATIONS {
            let sample = self.sample_x(t);
            if (sample - x).abs() < BEZIER_ACCURACY {
                break;
            }
            if sample < x {
                low = t;
            } else {
                high = t;
            }
            t = (low + high) * 0.5;
        }
        t
    }

    /// The eased progress at normalized time `x`.
    fn value(&self, x: f32) -> f32 {
        self.sample_y(self.solve(x))
    }

    /// The curve's slope dy/dx at normalized time `x`.
    fn slope(&self, x: f32) -> f32 {
        let t = self.solve(x);
        let dx = self.derivative_x(t);
        if dx.abs() < BEZIER_ACCURACY {
            return 0.0;
        }
        self.derivative_y(t) / dx
    }
}

#[cfg(test)]
mod tests {
    use super::{EASE_IN_OUT, Glide, segment_duration};
    use std::time::{Duration, Instant};

    const MAX: f32 = 10_000.0;

    #[track_caller]
    fn assert_close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.05, "{actual} != {expected}");
    }

    #[test]
    fn the_curve_eases_in_and_out_symmetrically() {
        assert_close(EASE_IN_OUT.value(0.0), 0.0);
        assert_close(EASE_IN_OUT.value(0.5), 0.5);
        assert_close(EASE_IN_OUT.value(1.0), 1.0);
        // Slow at both ends: behind linear early, ahead of it late.
        assert!(EASE_IN_OUT.value(0.25) < 0.25);
        assert!(EASE_IN_OUT.value(0.75) > 0.75);
        assert_close(EASE_IN_OUT.slope(0.0), 0.0);
        assert_close(EASE_IN_OUT.value(0.25) + EASE_IN_OUT.value(0.75), 1.0);
    }

    #[test]
    fn durations_shrink_from_200_to_100_ms_between_120_and_480_pixels() {
        let millis = |delta: f32| segment_duration(delta).as_secs_f32() * 1000.0;
        assert_close(millis(50.0), 200.0);
        assert_close(millis(100.0), 200.0);
        assert_close(millis(-120.0), 200.0);
        assert_close(millis(300.0), 150.0);
        assert_close(millis(480.0), 100.0);
        assert_close(millis(2000.0), 100.0);
    }

    #[test]
    fn one_notch_glides_from_rest_to_its_target_in_200_ms() {
        let start = Instant::now();
        let mut glide = Glide::default();
        assert!(!glide.is_active());

        glide.push(100.0, 20.0, MAX);
        assert!(glide.is_active());
        assert_eq!(glide.advance(start, 20.0, MAX), Some(20.0));
        let halfway = glide
            .advance(start + Duration::from_millis(100), 20.0, MAX)
            .unwrap();
        assert_close(halfway, 70.0);
        assert_eq!(
            glide.advance(start + Duration::from_millis(200), halfway, MAX),
            Some(120.0)
        );
        assert!(!glide.is_active());
        assert_eq!(
            glide.advance(start + Duration::from_millis(400), 120.0, MAX),
            None
        );
    }

    #[test]
    fn a_notch_mid_glide_extends_the_target_and_keeps_the_current_speed() {
        let start = Instant::now();
        let mut glide = Glide::default();
        glide.push(100.0, 0.0, MAX);
        glide.advance(start, 0.0, MAX);

        let at = start + Duration::from_millis(100);
        let before = glide.motion.unwrap();
        let (position, velocity) = (before.value(at), before.velocity(at));
        assert!(velocity > 0.0);

        // The second notch continues from the same place at the same speed,
        // instead of restarting from rest, and aims past the first target.
        glide.push(100.0, position, MAX);
        assert_close(glide.advance(at, position, MAX).unwrap(), position);
        let after = glide.motion.unwrap();
        assert_eq!(after.to, 200.0);
        assert!((after.velocity(at) - velocity).abs() < velocity * 0.01);
        // Bounded by 2.5 times the remaining distance over the speed.
        assert!(after.duration.as_secs_f32() <= (200.0 - position) / velocity * 2.5 + 1e-3);
        let end = at + after.duration;
        assert_eq!(glide.advance(end, position, MAX), Some(200.0));
        assert!(!glide.is_active());
    }

    #[test]
    fn targets_stay_within_the_document() {
        let start = Instant::now();
        let mut glide = Glide::default();
        glide.push(500.0, 900.0, 1000.0);
        glide.advance(start, 900.0, 1000.0);
        assert_eq!(glide.motion.unwrap().to, 1000.0);

        // Already at the bound, there is no new offset to produce on a frame.
        let mut glide = Glide::default();
        assert!(!glide.push(-50.0, 0.0, 1000.0));
        assert_eq!(glide.advance(start, 0.0, 1000.0), None);
        assert!(!glide.is_active());
    }

    #[test]
    fn a_shrunk_document_pulls_the_target_in_before_new_notches_apply() {
        let start = Instant::now();
        let mut glide = Glide::default();
        glide.push(100.0, 900.0, 1000.0);
        glide.advance(start, 900.0, 1000.0);

        // The document shrinks so the end is at 800, and a notch back up
        // arrives: it is measured from the new end, not the stale target.
        let at = start + Duration::from_millis(50);
        glide.push(-100.0, 800.0, 800.0);
        glide.advance(at, 800.0, 800.0);
        assert_eq!(glide.motion.unwrap().to, 700.0);
        let shown = glide.advance(at + Duration::from_secs(1), 800.0, 800.0);
        assert_eq!(shown, Some(700.0));
    }

    #[test]
    fn a_position_beyond_a_shrunk_document_restarts_from_the_bound() {
        let start = Instant::now();
        let mut glide = Glide::default();
        // Gliding up from 900 toward 700; the target stays valid when the
        // document shrinks to 800, but the current position does not.
        glide.push(-200.0, 900.0, 1000.0);
        glide.advance(start, 900.0, 1000.0);
        let shrunk = glide.advance(start + Duration::from_millis(20), 800.0, 800.0);
        assert_eq!(shrunk, Some(800.0));

        // Growing back must not reveal the old curve, which was still above
        // 800 at this time: the glide keeps moving up from the bound.
        let grown = glide
            .advance(start + Duration::from_millis(50), 800.0, 1000.0)
            .unwrap();
        assert!(grown <= 800.0, "{grown}");
        assert_eq!(
            glide.advance(start + Duration::from_secs(1), grown, 1000.0),
            Some(700.0)
        );
    }

    #[test]
    fn a_notch_that_leaves_the_target_unchanged_keeps_the_running_segment() {
        let start = Instant::now();
        let mut glide = Glide::default();
        glide.push(100.0, 0.0, 100.0);
        glide.advance(start, 0.0, 100.0);
        let segment = glide.motion.unwrap();

        // Already aiming at the bound: another notch changes nothing, so the
        // glide still ends on time.
        glide.push(100.0, 25.0, 100.0);
        glide.advance(start + Duration::from_millis(50), 25.0, 100.0);
        assert_eq!(glide.motion.unwrap(), segment);
        assert_eq!(
            glide.advance(start + Duration::from_millis(200), 90.0, 100.0),
            Some(100.0)
        );
    }

    #[test]
    fn each_notch_is_clamped_as_it_arrives_so_reversals_at_a_bound_still_scroll() {
        // At the top, an upward notch and then a downward one before the next
        // frame: the upward one can do nothing, the downward one still counts.
        let mut glide = Glide::default();
        assert!(!glide.push(-100.0, 0.0, MAX));
        assert!(!glide.is_active());
        assert!(glide.push(100.0, 0.0, MAX));
        let start = Instant::now();
        glide.advance(start, 0.0, MAX);
        assert_eq!(glide.motion.unwrap().to, 100.0);
    }

    #[test]
    fn cancelling_drops_queued_and_running_motion() {
        let start = Instant::now();
        let mut glide = Glide::default();
        glide.push(100.0, 0.0, MAX);
        glide.advance(start, 0.0, MAX);
        glide.push(50.0, 0.0, MAX);
        glide.cancel();
        assert!(!glide.is_active());
        assert_eq!(
            glide.advance(start + Duration::from_secs(1), 10.0, MAX),
            None
        );
    }
}
