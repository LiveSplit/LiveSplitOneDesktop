//! Hermetic traces of the production window-admission helpers.
//!
//! Callbacks record observations/effects using local state; no native window,
//! presenter, event loop or admission model is constructed. A supplied readiness
//! value is inert and does not simulate native permits. Explicit fixture dirty
//! resets do not stand in for testing actual successful-render acknowledgment.

use crate::runtime::application::{
    frame_clock::animation_deadline, windows::state::frame_admission::*,
};
use std::{
    cell::RefCell,
    error::Error,
    io, ptr,
    time::{Duration, Instant},
};

// Any nonzero size admits the native minimization observation. These dimensions
// are physical pixels; no native window is allocated at this size.
const WINDOW_SIZE: (u32, u32) = (640, 480);
// The existing fallback is 60 Hz, floored to whole nanoseconds. Spell out the
// contract independently of the production interval used by the helper.
const EXPECTED_SOFTWARE_INTERVAL: Duration = Duration::from_nanos(16_666_666);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    Minimized,
    Renderability,
    Readiness,
    Pacing,
    PostRedraw,
}

fn post_redraw(pending: &Cell<bool>, trace: &RefCell<Vec<Effect>>) {
    assert!(pending.get(), "native posting must observe a dirty frame");
    trace.borrow_mut().push(Effect::PostRedraw);
}

#[test]
fn redraw_requests_coalesce_until_dirty_is_cleared() {
    let pending = Cell::new(false);
    let trace = RefCell::new(Vec::new());
    request_redraw(&pending, || post_redraw(&pending, &trace));
    request_redraw(&pending, || post_redraw(&pending, &trace));
    assert!(pending.get());
    assert_eq!(trace.borrow().as_slice(), &[Effect::PostRedraw]);

    // This is only a fixture boundary, not real presenter completion.
    pending.set(false);
    request_redraw(&pending, || post_redraw(&pending, &trace));
    assert!(pending.get());

    assert_eq!(
        trace.borrow().as_slice(),
        &[Effect::PostRedraw, Effect::PostRedraw]
    );
}

#[test]
fn renderability_preserves_size_occlusion_and_minimized_query_order() {
    for (size, occluded, minimized, expected, queries) in [
        ((0, WINDOW_SIZE.1), false, None, false, 0),
        ((WINDOW_SIZE.0, 0), false, None, false, 0),
        ((0, 0), false, None, false, 0),
        (WINDOW_SIZE, true, None, false, 0),
        (WINDOW_SIZE, false, Some(true), false, 1),
        (WINDOW_SIZE, false, Some(false), true, 1),
        (WINDOW_SIZE, false, None, true, 1),
    ] {
        let observed = Cell::new(0);

        assert_eq!(
            can_render(size, occluded, || {
                observed.set(observed.get() + 1);
                minimized
            }),
            expected,
            "{size:?}, occluded {occluded}, minimized {minimized:?}"
        );

        assert_eq!(observed.get(), queries);
    }
}

#[test]
fn begin_marks_dirty_before_queries_and_retains_it() -> GuiResult<()> {
    for initially_dirty in [false, true] {
        for (renderable, ready, admitted, expected) in [
            (false, true, false, &[Effect::Renderability][..]),
            (
                true,
                false,
                false,
                &[Effect::Renderability, Effect::Readiness][..],
            ),
            (
                true,
                true,
                true,
                &[Effect::Renderability, Effect::Readiness][..],
            ),
        ] {
            let pending = Cell::new(initially_dirty);
            let trace = RefCell::new(Vec::new());

            assert_eq!(
                begin_redraw(
                    &pending,
                    || {
                        assert!(pending.get());
                        trace.borrow_mut().push(Effect::Renderability);
                        renderable
                    },
                    || {
                        assert!(pending.get());
                        trace.borrow_mut().push(Effect::Readiness);
                        Ok(ready)
                    },
                )?,
                admitted
            );

            assert!(pending.get());
            assert_eq!(trace.borrow().as_slice(), expected);
        }
    }

    Ok(())
}

#[test]
fn queued_redraw_waits_for_dirty_renderability_and_readiness() -> GuiResult<()> {
    for (dirty, renderable, ready, expected) in [
        (false, true, true, &[][..]),
        (true, false, true, &[Effect::Renderability][..]),
        (
            true,
            true,
            false,
            &[Effect::Renderability, Effect::Readiness][..],
        ),
        (
            true,
            true,
            true,
            &[Effect::Renderability, Effect::Readiness, Effect::PostRedraw][..],
        ),
    ] {
        let pending = Cell::new(dirty);
        let trace = RefCell::new(Vec::new());
        queue_ready_redraw(
            &pending,
            || {
                assert!(pending.get());
                trace.borrow_mut().push(Effect::Renderability);
                renderable
            },
            || {
                assert!(pending.get());
                trace.borrow_mut().push(Effect::Readiness);
                Ok(ready)
            },
            || post_redraw(&pending, &trace),
        )?;
        assert_eq!(pending.get(), dirty);
        assert_eq!(trace.borrow().as_slice(), expected);
    }

    Ok(())
}

#[test]
fn readiness_errors_propagate_without_clearing_dirty_or_posting() {
    #[derive(Debug)]
    enum Attempt {
        Begin,
        Queue,
    }

    for attempt in [Attempt::Begin, Attempt::Queue] {
        let pending = Cell::new(matches!(attempt, Attempt::Queue));
        let trace = RefCell::new(Vec::new());
        let expected: Box<dyn Error> = Box::new(io::Error::other("injected readiness failure"));
        let identity: *const dyn Error = expected.as_ref();

        let renderable = || {
            assert!(pending.get());
            trace.borrow_mut().push(Effect::Renderability);
            true
        };

        let readiness = || {
            assert!(pending.get());
            trace.borrow_mut().push(Effect::Readiness);
            Err(expected)
        };

        let result = match attempt {
            Attempt::Begin => begin_redraw(&pending, renderable, readiness).map(|_| ()),
            Attempt::Queue => queue_ready_redraw(&pending, renderable, readiness, || {
                post_redraw(&pending, &trace);
            }),
        };

        let Err(actual) = result else {
            panic!("{attempt:?} must propagate the injected readiness error");
        };

        assert!(ptr::eq(actual.as_ref(), identity), "{attempt:?}");
        assert!(pending.get());

        assert_eq!(
            trace.borrow().as_slice(),
            &[Effect::Renderability, Effect::Readiness]
        );
    }
}

#[test]
fn animation_deadlines_preserve_short_circuit_query_order() {
    let now = Instant::now();

    for (animation, renderable, dirty, paced, expected) in [
        (false, true, false, false, &[][..]),
        (true, false, false, false, &[Effect::Renderability][..]),
        (true, true, true, false, &[Effect::Renderability][..]),
        (
            true,
            true,
            false,
            true,
            &[Effect::Renderability, Effect::Pacing][..],
        ),
    ] {
        let pending = Cell::new(dirty);
        let trace = RefCell::new(Vec::new());

        assert_eq!(
            animation_deadline(
                animation,
                || {
                    trace.borrow_mut().push(Effect::Renderability);
                    renderable
                },
                &pending,
                || {
                    trace.borrow_mut().push(Effect::Pacing);
                    paced
                },
                None,
                now,
            ),
            None
        );

        assert_eq!(pending.get(), dirty);
        assert_eq!(trace.borrow().as_slice(), expected);
    }
}

#[test]
fn software_deadline_uses_now_first_and_retains_existing_presentation_deadline() {
    // Supply a later reference time instead of subtracting from Instant's
    // platform epoch: the past-deadline case remains deterministic and safe.
    const NOW_OFFSET: Duration = Duration::from_secs(1);
    let base = Instant::now();
    let now = base + NOW_OFFSET;
    let future_last = now + EXPECTED_SOFTWARE_INTERVAL;

    for (last, expected) in [
        (None, now),
        (Some(base), base + EXPECTED_SOFTWARE_INTERVAL),
        (Some(future_last), future_last + EXPECTED_SOFTWARE_INTERVAL),
    ] {
        let pending = Cell::new(false);
        let trace = RefCell::new(Vec::new());

        assert_eq!(
            animation_deadline(
                true,
                || {
                    trace.borrow_mut().push(Effect::Renderability);
                    true
                },
                &pending,
                || {
                    trace.borrow_mut().push(Effect::Pacing);
                    false
                },
                last,
                now,
            ),
            Some(expected)
        );

        assert!(!pending.get());

        assert_eq!(
            trace.borrow().as_slice(),
            &[Effect::Renderability, Effect::Pacing]
        );
    }
}

#[test]
fn admission_trace_coalesces_waits_and_posts_without_clearing_dirty() -> GuiResult<()> {
    let pending = Cell::new(false);
    let ready = Cell::new(false);
    let trace = RefCell::new(Vec::new());

    let renderable = || {
        assert!(pending.get());
        can_render(WINDOW_SIZE, false, || {
            trace.borrow_mut().push(Effect::Minimized);
            None
        })
    };

    let readiness = || {
        assert!(pending.get());
        trace.borrow_mut().push(Effect::Readiness);
        Ok(ready.get())
    };

    let post = || post_redraw(&pending, &trace);

    request_redraw(&pending, post);
    request_redraw(&pending, post);
    assert!(!begin_redraw(&pending, renderable, readiness)?);
    queue_ready_redraw(&pending, renderable, readiness, post)?;
    ready.set(true);
    queue_ready_redraw(&pending, renderable, readiness, post)?;
    assert!(begin_redraw(&pending, renderable, readiness)?);
    assert!(begin_redraw(&pending, renderable, readiness)?);
    assert!(pending.get());

    assert_eq!(
        trace.borrow().as_slice(),
        &[
            Effect::PostRedraw,
            Effect::Minimized,
            Effect::Readiness,
            Effect::Minimized,
            Effect::Readiness,
            Effect::Minimized,
            Effect::Readiness,
            Effect::PostRedraw,
            Effect::Minimized,
            Effect::Readiness,
            Effect::Minimized,
            Effect::Readiness,
        ]
    );

    Ok(())
}
