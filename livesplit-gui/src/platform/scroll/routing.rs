//! Which native scroll region receives each wheel event of a gesture.
//!
//! AppKit delivers a trackpad gesture as a sequence of phased wheel events
//! (may-begin, began, changed, ended, then momentum), and a scroll view must
//! receive the whole sequence to scroll, rubber-band and coast correctly. The
//! router picks one region per gesture and keeps it through the momentum, even
//! when later events report another window because the pointer moved. Plain
//! mouse wheels have no phase and pick a region per event.
//!
//! A gesture often starts with events that carry no movement. Their deltas do
//! not say which axis the user scrolls, so the deepest region that could
//! scroll along either axis is not necessarily the right one: a vertical
//! swipe over a wide but short table inside a vertical scroll panel belongs
//! to the panel. When the regions that would win vertically and horizontally
//! differ, the router holds the start events until the first movement decides
//! the axis, then delivers them to that axis's region before the movement
//! itself. Chromium resolves the same ambiguity the same way.
//!
//! This module is pure and generic over the region and event types, so it
//! owns no native state and can be tested on every platform. The caller hit
//! tests (returning nothing where no region may take a new gesture, such as a
//! window behind a modal dialog), delivers, and must not hold its router
//! borrow while delivering.

/// A wheel event's place in its gesture, from AppKit's phase and momentum
/// phase.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Phase {
    /// A plain mouse wheel event outside any gesture.
    Unphased,
    /// The fingers touched (may-begin). Always the first event of a gesture.
    Touch,
    /// The gesture began, either after a touch or as its first event.
    Begin,
    /// Movement or a stationary finger during the gesture.
    Continue,
    /// The fingers lifted; momentum events may follow.
    Lift,
    /// A momentum event after the fingers lifted.
    Momentum,
    /// The gesture or its momentum ended or was cancelled.
    End,
}

/// One wheel event's routing inputs. Deltas are absolute magnitudes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub(crate) phase: Phase,
    pub(crate) dx: f64,
    pub(crate) dy: f64,
}

impl Sample {
    fn moves(&self) -> bool {
        self.dx != 0.0 || self.dy != 0.0
    }
}

/// What the caller does with the event just routed.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Route<T> {
    /// No region takes it; the event continues to the window.
    Pass,
    /// Deliver it to this region.
    Deliver(T),
    /// The router keeps it until the gesture's axis is known.
    Hold,
    /// Deliver the events from `take_held` to this region, then this one.
    Flush(T),
}

enum Gesture<T> {
    Idle,
    Latched(T),
    /// Start events are held until movement decides between the deepest
    /// vertically and horizontally scrollable regions, which differ.
    Pending {
        vertical: Option<T>,
        horizontal: Option<T>,
        // Whether a began event is among the held ones. A second one starts
        // a new gesture: the previous one ended where this application could
        // not see it, such as over another application's window.
        began: bool,
    },
}

pub(crate) struct Router<T, E> {
    gesture: Gesture<T>,
    // Retains its capacity between ambiguous gestures.
    held: Vec<E>,
}

impl<T: Clone + PartialEq, E> Default for Router<T, E> {
    fn default() -> Self {
        Self {
            gesture: Gesture::Idle,
            held: Vec::new(),
        }
    }
}

impl<T: Clone + PartialEq, E> Router<T, E> {
    /// Route `event`. `hit(dx, dy)` returns the deepest region under the
    /// pointer that can scroll for those deltas; zero deltas accept either
    /// axis. Only plain wheel events and gesture starts are hit tested.
    pub(crate) fn route(
        &mut self,
        event: E,
        sample: Sample,
        hit: impl Fn(f64, f64) -> Option<T>,
    ) -> Route<T> {
        let joins_pending = matches!(
            (&self.gesture, sample.phase),
            (Gesture::Pending { began: false, .. }, Phase::Begin)
        );
        match sample.phase {
            Phase::Unphased => {
                return hit(sample.dx, sample.dy).map_or(Route::Pass, Route::Deliver);
            }
            // A began event after a held touch belongs to the same gesture.
            // When it already moves, it decides the axis below like any
            // other movement, so the held touch is delivered first.
            Phase::Begin if joins_pending => {
                if let Gesture::Pending { began, .. } = &mut self.gesture {
                    *began = true;
                }
            }
            Phase::Touch | Phase::Begin => self.start(sample, &hit),
            _ => {}
        }

        let route = match &self.gesture {
            Gesture::Idle => Route::Pass,
            Gesture::Latched(target) => Route::Deliver(target.clone()),
            Gesture::Pending {
                vertical,
                horizontal,
                ..
            } => {
                if !sample.moves()
                    && matches!(sample.phase, Phase::Touch | Phase::Begin | Phase::Continue)
                {
                    self.held.push(event);
                    return Route::Hold;
                }

                // The dominant axis decides, as in hit testing. Lifting or
                // ending without any movement falls back to vertical
                // scrolling, the common case. One of the two always exists.
                let (preferred, other) = if sample.dx > sample.dy {
                    (horizontal, vertical)
                } else {
                    (vertical, horizontal)
                };
                let Some(target) = preferred.as_ref().or(other.as_ref()).cloned() else {
                    self.reset();
                    return Route::Pass;
                };
                self.gesture = Gesture::Latched(target.clone());
                self.held.push(event);
                Route::Flush(target)
            }
        };

        if sample.phase == Phase::End {
            self.gesture = Gesture::Idle;
        }
        route
    }

    /// Picks the region for a new gesture, dropping any events still held
    /// from one whose end was never seen.
    fn start(&mut self, sample: Sample, hit: &impl Fn(f64, f64) -> Option<T>) {
        self.held.clear();
        if sample.moves() {
            self.gesture = hit(sample.dx, sample.dy).map_or(Gesture::Idle, Gesture::Latched);
            return;
        }

        self.gesture = match (hit(0.0, 1.0), hit(1.0, 0.0)) {
            (None, None) => Gesture::Idle,
            // One region, or only one axis that could scroll at all: nothing
            // to decide.
            (Some(target), None) | (None, Some(target)) => Gesture::Latched(target),
            (Some(vertical), Some(horizontal)) if vertical == horizontal => {
                Gesture::Latched(vertical)
            }
            (vertical, horizontal) => Gesture::Pending {
                vertical,
                horizontal,
                began: sample.phase == Phase::Begin,
            },
        };
    }

    /// The held events, oldest first, after a `Flush`. The last one is the
    /// event that decided the gesture.
    pub(crate) fn take_held(&mut self) -> std::vec::Drain<'_, E> {
        self.held.drain(..)
    }

    /// Drops the gesture in progress and its held events. Its remaining
    /// events pass until the next gesture starts.
    pub(crate) fn reset(&mut self) {
        self.gesture = Gesture::Idle;
        self.held.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{Phase, Route, Router, Sample};

    /// A wide but short table (horizontal only) inside a vertical panel.
    const PANEL: u8 = 1;
    const TABLE: u8 = 2;

    fn hit(dx: f64, dy: f64) -> Option<u8> {
        if dx > dy { Some(TABLE) } else { Some(PANEL) }
    }

    /// Hit testing over a window that no region may take a gesture from.
    fn nowhere(_: f64, _: f64) -> Option<u8> {
        None
    }

    fn sample(phase: Phase, dx: f64, dy: f64) -> Sample {
        Sample { phase, dx, dy }
    }

    #[test]
    fn a_still_start_waits_for_the_first_movement_to_pick_the_axis() {
        let mut router = Router::<u8, &str>::default();

        assert_eq!(
            router.route("may", sample(Phase::Touch, 0.0, 0.0), hit),
            Route::Hold
        );
        assert_eq!(
            router.route("began", sample(Phase::Begin, 0.0, 0.0), hit),
            Route::Hold
        );
        assert_eq!(
            router.route("move", sample(Phase::Continue, 0.0, 4.0), hit),
            Route::Flush(PANEL)
        );
        assert_eq!(
            router.take_held().collect::<Vec<_>>(),
            ["may", "began", "move"]
        );

        // The decision holds through the rest of the gesture and its momentum,
        // even when a later event leans the other way or the pointer has left
        // for a window no gesture could start in.
        assert_eq!(
            router.route("sideways", sample(Phase::Continue, 6.0, 1.0), hit),
            Route::Deliver(PANEL)
        );
        assert_eq!(
            router.route("elsewhere", sample(Phase::Continue, 0.0, 3.0), nowhere),
            Route::Deliver(PANEL)
        );
        assert_eq!(
            router.route("lift", sample(Phase::Lift, 0.0, 0.0), hit),
            Route::Deliver(PANEL)
        );
        assert_eq!(
            router.route("coast", sample(Phase::Momentum, 0.0, 2.0), hit),
            Route::Deliver(PANEL)
        );
        assert_eq!(
            router.route("stop", sample(Phase::End, 0.0, 0.0), hit),
            Route::Deliver(PANEL)
        );
        assert_eq!(
            router.route("late", sample(Phase::Continue, 0.0, 1.0), hit),
            Route::Pass
        );
    }

    #[test]
    fn a_horizontal_first_movement_picks_the_horizontal_region() {
        let mut router = Router::<u8, &str>::default();

        assert_eq!(
            router.route("began", sample(Phase::Begin, 0.0, 0.0), hit),
            Route::Hold
        );
        assert_eq!(
            router.route("move", sample(Phase::Continue, 3.0, 1.0), hit),
            Route::Flush(TABLE)
        );
        assert_eq!(router.take_held().count(), 2);
    }

    #[test]
    fn a_began_that_moves_after_a_still_touch_delivers_the_touch_first() {
        let mut router = Router::<u8, &str>::default();

        assert_eq!(
            router.route("may", sample(Phase::Touch, 0.0, 0.0), hit),
            Route::Hold
        );
        assert_eq!(
            router.route("began", sample(Phase::Begin, 2.0, 0.0), hit),
            Route::Flush(TABLE)
        );
        assert_eq!(router.take_held().collect::<Vec<_>>(), ["may", "began"]);
    }

    #[test]
    fn a_new_gesture_drops_the_held_start_of_one_that_never_ended() {
        let mut router = Router::<u8, &str>::default();

        assert_eq!(
            router.route("old began", sample(Phase::Begin, 0.0, 0.0), hit),
            Route::Hold
        );
        assert_eq!(
            router.route("new began", sample(Phase::Begin, 0.0, 0.0), hit),
            Route::Hold
        );
        assert_eq!(
            router.route("new move", sample(Phase::Continue, 0.0, 1.0), hit),
            Route::Flush(PANEL)
        );
        assert_eq!(
            router.take_held().collect::<Vec<_>>(),
            ["new began", "new move"]
        );

        // A touch always starts a new gesture.
        assert_eq!(
            router.route("old may", sample(Phase::Touch, 0.0, 0.0), hit),
            Route::Hold
        );
        assert_eq!(
            router.route("new may", sample(Phase::Touch, 0.0, 0.0), hit),
            Route::Hold
        );
        assert_eq!(
            router.route("new move", sample(Phase::Continue, 0.0, 1.0), hit),
            Route::Flush(PANEL)
        );
        assert_eq!(
            router.take_held().collect::<Vec<_>>(),
            ["new may", "new move"]
        );
    }

    #[test]
    fn an_unambiguous_start_is_delivered_at_once() {
        let mut router = Router::<u8, &str>::default();
        let only_panel = |_: f64, _: f64| Some(PANEL);

        assert_eq!(
            router.route("began", sample(Phase::Begin, 0.0, 0.0), only_panel),
            Route::Deliver(PANEL)
        );
        assert_eq!(router.take_held().count(), 0);

        // Only one axis could scroll at all: nothing to wait for.
        let only_vertical = |dx: f64, dy: f64| (dy >= dx).then_some(PANEL);
        assert_eq!(
            router.route("began", sample(Phase::Begin, 0.0, 0.0), only_vertical),
            Route::Deliver(PANEL)
        );

        // A start that already moves is hit tested with its own deltas.
        assert_eq!(
            router.route("began", sample(Phase::Begin, 5.0, 0.0), hit),
            Route::Deliver(TABLE)
        );
        assert_eq!(
            router.route("plain", sample(Phase::Unphased, 0.0, 1.0), hit),
            Route::Deliver(PANEL)
        );
        assert_eq!(
            router.route("plain", sample(Phase::Unphased, 1.0, 0.0), nowhere),
            Route::Pass
        );
    }

    #[test]
    fn a_touch_without_movement_still_reaches_one_region() {
        let mut router = Router::<u8, &str>::default();

        assert_eq!(
            router.route("may", sample(Phase::Touch, 0.0, 0.0), hit),
            Route::Hold
        );
        assert_eq!(
            router.route("cancel", sample(Phase::End, 0.0, 0.0), hit),
            Route::Flush(PANEL)
        );
        assert_eq!(router.take_held().collect::<Vec<_>>(), ["may", "cancel"]);
        assert_eq!(
            router.route("next", sample(Phase::Continue, 0.0, 1.0), hit),
            Route::Pass
        );
    }

    #[test]
    fn a_reset_drops_the_gesture_until_the_next_one_starts() {
        let mut router = Router::<u8, &str>::default();

        assert_eq!(
            router.route("began", sample(Phase::Begin, 0.0, 0.0), hit),
            Route::Hold
        );
        router.reset();
        assert_eq!(router.take_held().count(), 0);
        assert_eq!(
            router.route("move", sample(Phase::Continue, 0.0, 4.0), hit),
            Route::Pass
        );

        // A window behind a modal dialog starts no gesture.
        assert_eq!(
            router.route("began", sample(Phase::Begin, 0.0, 4.0), nowhere),
            Route::Pass
        );
        assert_eq!(
            router.route("move", sample(Phase::Continue, 0.0, 4.0), hit),
            Route::Pass
        );
        assert_eq!(
            router.route("began", sample(Phase::Begin, 0.0, 4.0), hit),
            Route::Deliver(PANEL)
        );
    }
}
