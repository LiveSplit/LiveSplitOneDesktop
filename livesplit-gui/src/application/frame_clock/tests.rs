//! Windowless timing decisions and runtime wake ownership.
//!
//! Explicit instants and instance-owned state check fallback, content/caret work,
//! idle disarming and phase reset. Only the ownership case creates the existing
//! backend worker, with no deadline, display, GPU or process-global callback.

use crate::{
    application::frame_clock::*, platform::pacing::start_frame_wake_scheduler, wake::WakeHandle,
};
use std::{
    iter,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

// Positive synthetic offsets avoid sleeping and subtraction from Instant's epoch.
const STEP: Duration = Duration::from_secs(1);
// Independent oracle for the established 60 Hz software fallback.
const EXPECTED_SOFTWARE_INTERVAL: Duration = Duration::from_nanos(16_666_666);

#[track_caller]
fn blink() -> CaretBlink {
    CaretBlink::from_millis(600, 500).unwrap()
}

#[test]
fn native_and_dirty_frames_keep_independent_content_and_caret_work() {
    let base = Instant::now();
    let mut timing = WindowFrameClock::new(base, blink());
    timing.record_rendered_frame(base, true);
    let now = base + STEP;
    let fallback = base + EXPECTED_SOFTWARE_INTERVAL;

    for native in [false, true] {
        for dirty in [false, true] {
            for renderable in [false, true] {
                let pending = Cell::new(dirty);
                let animation =
                    timing.animation_deadline(true, || renderable, &pending, || native, now);

                assert_eq!(
                    animation,
                    (!native && !dirty && renderable).then_some(fallback)
                );

                assert_eq!(
                    pending.get(),
                    dirty,
                    "selecting a deadline never acknowledges a frame"
                );

                for (content, caret) in [
                    (None, None),
                    (Some(now), None),
                    (None, Some(now)),
                    (Some(now + STEP), Some(now)),
                ] {
                    let deadline = FrameClock::window_deadline(
                        FrameRequest {
                            animation: true,
                            deadline: content,
                        },
                        animation,
                        caret,
                    );

                    assert_eq!(
                        deadline,
                        [content, animation, caret].into_iter().flatten().min()
                    );

                    if native || dirty || !renderable {
                        assert_eq!(deadline, content.into_iter().chain(caret).min());
                    }
                }
            }
        }
    }
}

#[test]
fn deadline_publication_selects_earliest_work_and_disarms_when_idle() {
    let now = Instant::now();
    let selected = Cell::new(None);

    let flow = publish_deadline(
        [now + STEP, now, now + STEP + STEP].into_iter(),
        |deadline| selected.set(deadline),
    );

    assert_eq!(selected.get(), Some(now));
    assert_eq!(flow, frame_control_flow(Some(now)));

    assert_eq!(
        publish_deadline(iter::empty(), |deadline| selected.set(deadline)),
        ControlFlow::Wait
    );

    assert_eq!(
        selected.get(),
        None,
        "idle must cancel the previously selected deadline"
    );
}

#[test]
fn caret_phase_reset_keeps_last_drawn_history_and_isolated_window_timing() {
    let base = Instant::now();
    let mut timing = WindowFrameClock::new(base, blink());
    let other = WindowFrameClock::new(base, blink());

    assert!(
        !timing.caret_changed_at(base),
        "no redraw is needed before a caret was drawn"
    );

    timing.record_rendered_frame(base, true);

    for (offset, visible, next) in [(200, true, 600), (700, false, 1100), (1200, true, 1700)] {
        let now = base + Duration::from_millis(offset);
        assert_eq!(timing.caret_is_visible_at(now), visible);
        assert_eq!(timing.caret_changed_at(now), !visible);
        let expected = base + Duration::from_millis(next);
        let actual = timing.next_caret_toggle_at(now);
        assert_eq!(actual, Some(expected));
        assert!(actual.unwrap() > now);
    }

    let reset_at = base + Duration::from_millis(700);
    timing.reset_caret_blink(reset_at);
    assert!(timing.caret_is_visible_at(reset_at));
    assert!(!other.caret_is_visible_at(reset_at));
    assert_eq!(timing.last_rendered_caret_visible(), Some(true));
    assert_eq!(timing.last_presented_at(), Some(base));
}

#[test]
fn disabling_blink_repaints_a_hidden_caret_once_then_disarms_its_deadline() {
    let base = Instant::now();
    let hidden_at = base + Duration::from_millis(700);
    let mut timing = WindowFrameClock::new(base, blink());
    let other = WindowFrameClock::new(base, blink());
    timing.record_rendered_frame(hidden_at, false);
    timing.set_caret_blink(CaretBlink::STEADY, hidden_at);
    assert!(timing.caret_changed_at(hidden_at));
    assert!(timing.caret_is_visible_at(hidden_at));
    assert_eq!(timing.next_caret_toggle_at(hidden_at), None);
    assert!(!other.caret_is_visible_at(hidden_at));

    timing.record_rendered_frame(hidden_at, true);
    assert!(!timing.caret_changed_at(hidden_at + STEP));

    assert_eq!(
        FrameClock::window_deadline(
            FrameRequest::default(),
            None,
            timing.next_caret_toggle_at(hidden_at + STEP),
        ),
        None,
        "a focused steady caret must leave idle content asleep"
    );

    timing.set_caret_blink(blink(), hidden_at + STEP);

    assert_eq!(
        timing.next_caret_toggle_at(hidden_at + STEP),
        Some(hidden_at + STEP + Duration::from_millis(600))
    );

    timing.set_caret_blink(blink(), hidden_at + STEP + Duration::from_millis(200));

    assert_eq!(
        timing.next_caret_toggle_at(hidden_at + STEP + Duration::from_millis(200)),
        Some(hidden_at + STEP + Duration::from_millis(600)),
        "an unchanged observation must not restart the blink phase"
    );
}

#[test]
fn idle_content_does_not_sample_the_animation_clock() {
    assert_eq!(
        FrameClock::animation_time(false, || panic!("idle content has no animation time")),
        None
    );

    let admitted_at = Instant::now();

    assert_eq!(
        FrameClock::animation_time(true, || admitted_at),
        Some(admitted_at)
    );
}

struct CallbackDrop(Arc<AtomicUsize>);

impl Drop for CallbackDrop {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn frame_clock_drop_retains_the_backends_original_wake_owner() {
    let drops = Arc::new(AtomicUsize::new(0));
    let wakes = Arc::new(AtomicUsize::new(0));
    {
        let probe = CallbackDrop(drops.clone());
        let callback_wakes = wakes.clone();
        let wake = WakeHandle::from_callback(move || {
            let _keep_alive = &probe;
            callback_wakes.fetch_add(1, Ordering::SeqCst);
        });
        let (scheduler, _retained_wake) = start_frame_wake_scheduler(wake);
        {
            let clock = FrameClock::new(scheduler);
            assert_eq!(clock.control_flow(iter::empty()), ControlFlow::Wait);
            assert_eq!(drops.load(Ordering::SeqCst), 0);
        }

        assert_eq!(
            drops.load(Ordering::SeqCst),
            usize::from(cfg!(target_os = "windows"))
        );
    }

    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
}
