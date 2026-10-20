//! Window-free startup ownership and event-loop deadline-policy checks.
//!
//! These tests call the selected production facade and the actual Windows worker.
//! The existing injected wake effect needs no event loop, desktop, GPU or global
//! state. Callback destruction observes ownership; native pacing remains separate.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use winit::event_loop::ControlFlow;

use crate::{
    platform::pacing::{frame_control_flow, start_frame_wake_scheduler},
    wake::WakeHandle,
};

// A distinct future fixture only; no test waits for this duration or schedules it.
const DEADLINE_OFFSET: Duration = Duration::from_secs(1);

#[test]
fn control_flow_preserves_selected_deadline_policy() {
    let now = Instant::now();
    assert_eq!(frame_control_flow(None), ControlFlow::Wait);

    for deadline in [now, now + DEADLINE_OFFSET] {
        let expected = if cfg!(target_os = "windows") {
            ControlFlow::Wait
        } else {
            ControlFlow::WaitUntil(deadline)
        };

        assert_eq!(frame_control_flow(Some(deadline)), expected);
    }
}

struct CallbackDrop(Arc<AtomicUsize>);

impl Drop for CallbackDrop {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn startup_keeps_wake_with_its_original_owner() {
    let drops = Arc::new(AtomicUsize::new(0));
    let wakes = Arc::new(AtomicUsize::new(0));
    {
        let probe = CallbackDrop(drops.clone());
        let callback_wakes = wakes.clone();
        let wake = WakeHandle::from_callback(move || {
            // Capture the actual callback-owned probe even with no deadline.
            let _keep_alive = &probe;
            callback_wakes.fetch_add(1, Ordering::SeqCst);
        });
        let (scheduler, _retained_wake) = start_frame_wake_scheduler(wake);
        {
            // End the scheduler's real ownership scope before the caller guard.
            // The portable scheduler is a unit value with no destructor.
            let _scheduler = scheduler;
            assert_eq!(drops.load(Ordering::SeqCst), 0);
        }

        assert_eq!(
            drops.load(Ordering::SeqCst),
            usize::from(cfg!(target_os = "windows")),
            "Windows joins/releases the callback; portable retains it in the caller guard"
        );
    }

    assert_eq!(drops.load(Ordering::SeqCst), 1);
    assert_eq!(wakes.load(Ordering::SeqCst), 0);
}
