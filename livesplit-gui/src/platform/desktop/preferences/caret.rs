//! Validated blink phases, independent of native APIs and window state.
//!
//! This value owns no clock or wake source. Millisecond construction matches OS
//! settings and bounds the cycle so nanosecond phase arithmetic cannot overflow.
//! A steady caret has no next transition and must never schedule a timer wake.

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CaretBlink(Option<Phases>);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Phases {
    visible: Duration,
    cycle: Duration,
}

impl CaretBlink {
    pub(crate) const STEADY: Self = Self(None);

    /// Reject empty phases; each transition must lie strictly in the future.
    /// Both arguments are milliseconds, not an entire blink cycle.
    pub(crate) const fn from_millis(visible: u32, hidden: u32) -> Option<Self> {
        if visible == 0 || hidden == 0 {
            return None;
        }

        Some(Self(Some(Phases {
            visible: Duration::from_millis(visible as u64),
            cycle: Duration::from_millis(visible as u64 + hidden as u64),
        })))
    }

    /// Return visibility and the next transition relative to this window's
    /// reset. Integer phases stay accurate even after long uninterrupted runs.
    pub(crate) fn sample(self, reset: Instant, now: Instant) -> (bool, Option<Instant>) {
        let Some(phases) = self.0 else {
            return (true, None);
        };

        // Two u32 millisecond phases fit in u64 nanoseconds. Reducing before
        // conversion also accommodates arbitrarily long elapsed Instants.
        let phase = Duration::from_nanos(
            (now.saturating_duration_since(reset).as_nanos() % phases.cycle.as_nanos()) as u64,
        );
        let visible = phase < phases.visible;
        let boundary = if visible {
            phases.visible
        } else {
            phases.cycle
        };
        (visible, now.checked_add(boundary - phase))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_phases_are_rejected_and_a_steady_caret_has_no_deadline() {
        assert!(CaretBlink::from_millis(0, 500).is_none());
        assert!(CaretBlink::from_millis(500, 0).is_none());
        let now = Instant::now();
        assert_eq!(CaretBlink::STEADY.sample(now, now), (true, None));
    }

    #[test]
    fn exact_boundaries_and_long_elapsed_times_always_schedule_future_work() {
        let blink = CaretBlink::from_millis(600, 500).unwrap();
        let base = Instant::now();

        // Whole cycles make the long-running case independent of the oracle's
        // phase. A nanosecond before each edge must retain that precision.
        for cycles in [0, 1, 1_000_000_000_u64] {
            let cycle_start = base + Duration::from_millis(cycles * 1100);

            for (nanos, visible, next_ms) in [
                (0, true, 600),
                (599_999_999, true, 600),
                (600_000_000, false, 1100),
                (1_099_999_999, false, 1100),
                (1_100_000_000, true, 1700),
            ] {
                let now = cycle_start + Duration::from_nanos(nanos);
                let (actual_visible, deadline) = blink.sample(base, now);
                assert_eq!(actual_visible, visible);
                assert_eq!(deadline, Some(cycle_start + Duration::from_millis(next_ms)));
                assert!(deadline.unwrap() > now);
            }
        }

        let largest = CaretBlink::from_millis(u32::MAX, u32::MAX).unwrap();

        assert_eq!(
            largest.sample(base, base),
            (true, Some(base + Duration::from_millis(u32::MAX as u64)))
        );
    }
}
