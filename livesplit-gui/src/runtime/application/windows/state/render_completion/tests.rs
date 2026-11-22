//! Hermetic regressions of the production render-completion protocol.
//!
//! Local timing is passed directly to the helper, without constructing a native
//! window or duplicating completion logic. Drop payloads borrow a test-local trace;
//! there is no shared global state, reference cycle, thread or required 'static
//! lifetime. Fixed clock values check acknowledgment, not native presentation.

use crate::{
    platform::desktop::preferences::CaretBlink,
    runtime::application::windows::state::{frame_admission, render_completion::*},
};
use dpi::LogicalSize;
use std::{
    cell::RefCell,
    error::Error,
    io,
    panic::{self, AssertUnwindSafe},
    ptr,
    time::Duration,
};

// Positive offsets avoid subtracting from an Instant's platform epoch. One second
// separates fixture completions without relying on a clock advancing or sleeping.
const COMPLETION_OFFSET: Duration = Duration::from_secs(1);
// The software fallback runs at 60 Hz, floored to whole nanoseconds. This oracle
// deliberately does not reuse the production interval constant.
const EXPECTED_SOFTWARE_INTERVAL: Duration = Duration::from_nanos(16_666_666);
// Logical pixels returned by application drawing; no window is created or resized.
const REQUESTED_SIZE: LogicalSize<f64> = LogicalSize::new(320.0, 240.0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    Post,
    Readiness,
    Clock,
    DropValue,
}

type Trace = RefCell<Vec<Effect>>;

// Intentionally non-Clone and borrowed: completion must return the original value
// without copying it, keeping it alive until its caller chooses to release it.
struct DrawValue<'a>(&'a Trace);

impl Drop for DrawValue<'_> {
    fn drop(&mut self) {
        self.0.borrow_mut().push(Effect::DropValue);
    }
}

fn clock_with_history(anchor: Instant, previous: Option<(Instant, bool)>) -> WindowFrameClock {
    let mut timing = WindowFrameClock::new(anchor, CaretBlink::STEADY);

    if let Some((at, caret)) = previous {
        timing.record_rendered_frame(at, caret);
    }

    timing
}

#[test]
fn successful_render_records_timestamp_and_caret_after_clearing_dirty() -> GuiResult<()> {
    let anchor = Instant::now();
    let completed_at = anchor + COMPLETION_OFFSET;

    for initially_dirty in [false, true] {
        for caret_visible in [false, true] {
            for previous in [None, Some((anchor, !caret_visible))] {
                for expected in [None, Some(REQUESTED_SIZE)] {
                    let pending = Cell::new(initially_dirty);
                    let mut timing = clock_with_history(anchor, previous);
                    let samples = Cell::new(0);
                    let actual =
                        finish(Ok(expected), &pending, &mut timing, caret_visible, || {
                            assert!(!pending.get(), "dirty must clear before clock sampling");
                            samples.set(samples.get() + 1);
                            completed_at
                        })?;
                    assert_eq!(actual, expected);
                    assert!(!pending.get());
                    assert_eq!(samples.get(), 1);
                    assert_eq!(timing.last_presented_at(), Some(completed_at));
                    assert_eq!(timing.last_rendered_caret_visible(), Some(caret_visible));
                }
            }
        }
    }

    Ok(())
}

#[test]
fn successful_render_returns_move_only_value_by_identity() -> GuiResult<()> {
    let trace = Trace::default();
    let original = Box::new(DrawValue(&trace));
    let identity: *const DrawValue<'_> = original.as_ref();
    let pending = Cell::new(true);
    let completed_at = Instant::now();
    let mut timing = WindowFrameClock::new(completed_at, CaretBlink::STEADY);
    let actual = finish(Ok(original), &pending, &mut timing, true, || {
        assert!(!pending.get());

        assert!(
            trace.borrow().is_empty(),
            "the drawn value must remain alive"
        );

        trace.borrow_mut().push(Effect::Clock);
        completed_at
    })?;
    assert!(ptr::eq(actual.as_ref(), identity));
    assert_eq!(trace.borrow().as_slice(), &[Effect::Clock]);
    drop(actual);

    assert_eq!(
        trace.borrow().as_slice(),
        &[Effect::Clock, Effect::DropValue]
    );

    Ok(())
}

#[test]
fn render_error_retains_acknowledgment_state_and_skips_clock() {
    let previous_time = Instant::now();

    for initially_dirty in [false, true] {
        for previous in [None, Some((previous_time, false))] {
            let pending = Cell::new(initially_dirty);
            let mut timing = clock_with_history(previous_time, previous);
            let original: Box<dyn Error> = Box::new(io::Error::other("injected presenter failure"));
            let identity: *const dyn Error = original.as_ref();
            let result = finish::<()>(Err(original), &pending, &mut timing, true, || {
                panic!("a failed render must not sample the completion clock")
            });
            let Err(actual) = result else {
                panic!("the injected presenter failure must propagate");
            };

            assert!(ptr::eq(actual.as_ref(), identity));
            assert_eq!(pending.get(), initially_dirty);
            assert_eq!(timing.last_presented_at(), previous.map(|(time, _)| time));

            assert_eq!(
                timing.last_rendered_caret_visible(),
                previous.map(|(_, caret)| caret)
            );
        }
    }
}

#[test]
fn clock_unwind_clears_dirty_before_leaving_history_unchanged() {
    let trace = Trace::default();
    let pending = Cell::new(true);
    let previous_time = Instant::now();
    let mut timing = clock_with_history(previous_time, Some((previous_time, false)));
    let original = Box::new(DrawValue(&trace));
    // The injected clock deliberately unwinds while borrowing fixture fields.
    // Catch it locally so we can inspect statement/drop order; no panic hook or
    // process-global state changes, and no claim that Instant::now normally fails.
    let caught = panic::catch_unwind(AssertUnwindSafe(|| {
        finish(Ok(original), &pending, &mut timing, true, || {
            assert!(!pending.get(), "dirty must clear before clock sampling");
            trace.borrow_mut().push(Effect::Clock);
            panic!("injected completion clock failure")
        })
    }));
    assert!(caught.is_err());
    assert!(!pending.get());
    assert_eq!(timing.last_presented_at(), Some(previous_time));
    assert_eq!(timing.last_rendered_caret_visible(), Some(false));

    assert_eq!(
        trace.borrow().as_slice(),
        &[Effect::Clock, Effect::DropValue]
    );
}

#[test]
fn completion_reopens_coalescing_and_advances_software_deadline() -> GuiResult<()> {
    let trace = Trace::default();
    let pending = Cell::new(false);
    let anchor = Instant::now();
    let mut timing = WindowFrameClock::new(anchor, CaretBlink::STEADY);
    let first_completion = anchor + COMPLETION_OFFSET;
    let second_completion = first_completion + COMPLETION_OFFSET;

    let post = || {
        assert!(pending.get());
        trace.borrow_mut().push(Effect::Post);
    };

    for (caret_visible, completed_at) in [(true, first_completion), (false, second_completion)] {
        frame_admission::request_redraw(&pending, post);
        frame_admission::request_redraw(&pending, post);
        assert!(frame_admission::begin_redraw(
            &pending,
            || true,
            || {
                assert!(pending.get());
                trace.borrow_mut().push(Effect::Readiness);
                Ok(true)
            },
        )?);
        assert!(pending.get(), "admission must not acknowledge the frame");

        assert_eq!(
            timing.animation_deadline(true, || true, &pending, || false, completed_at),
            None,
        );

        finish(Ok(()), &pending, &mut timing, caret_visible, || {
            assert!(!pending.get());
            trace.borrow_mut().push(Effect::Clock);
            completed_at
        })?;
        assert!(!pending.get());
        assert_eq!(timing.last_presented_at(), Some(completed_at));
        assert_eq!(timing.last_rendered_caret_visible(), Some(caret_visible));

        assert_eq!(
            timing.animation_deadline(true, || true, &pending, || false, completed_at),
            Some(completed_at + EXPECTED_SOFTWARE_INTERVAL),
        );
    }

    assert_eq!(
        trace.borrow().as_slice(),
        &[
            Effect::Post,
            Effect::Readiness,
            Effect::Clock,
            Effect::Post,
            Effect::Readiness,
            Effect::Clock,
        ],
    );

    Ok(())
}
